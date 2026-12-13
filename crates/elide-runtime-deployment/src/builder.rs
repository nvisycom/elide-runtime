//! Building a [`Deployment`] in code.

use elide::Result;
use elide::primitive::LanguageTag;
use hipstr::HipStr;

use crate::Deployment;
use crate::component::{
    Availability, Component, Enrichers, LlmBackend, NerBackend, OcrBackend, Recognizers, SttBackend,
};
use crate::feature::{Lingua, RateLimit};

/// Builds a [`Deployment`] in code, the counterpart to loading one from a file.
///
/// Lowers into exactly the value a configuration file deserializes into, so the
/// two paths cannot drift. Lineups a deployment does not configure are simply
/// never mentioned.
///
/// Each `ner`/`llm`/`ocr`/`stt` call opens a [`ComponentEntry`], which takes
/// that component's optional settings and returns here on [`finish`].
///
/// [`finish`]: ComponentEntry::finish
#[derive(Debug, Clone, Default)]
pub struct DeploymentBuilder {
    recognizers: Recognizers,
    enrichers: Enrichers,
    availability: Availability,
    /// Language candidates as given, parsed into tags by [`build`].
    ///
    /// [`build`]: Self::build
    languages: Vec<String>,
}

impl DeploymentBuilder {
    /// An empty builder: no components, everything available.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a NER recognizer called `name`, returning a [`ComponentEntry`] for
    /// its settings.
    #[must_use]
    pub fn ner(
        self,
        name: impl Into<HipStr<'static>>,
        backend: NerBackend,
    ) -> ComponentEntry<NerBackend> {
        ComponentEntry::new(self, name, backend)
    }

    /// Add an LLM recognizer called `name`, returning a [`ComponentEntry`] for
    /// its settings.
    #[must_use]
    pub fn llm(
        self,
        name: impl Into<HipStr<'static>>,
        backend: LlmBackend,
    ) -> ComponentEntry<LlmBackend> {
        ComponentEntry::new(self, name, backend)
    }

    /// Add an OCR enricher called `name`, returning a [`ComponentEntry`] for
    /// its settings.
    #[must_use]
    pub fn ocr(
        self,
        name: impl Into<HipStr<'static>>,
        backend: OcrBackend,
    ) -> ComponentEntry<OcrBackend> {
        ComponentEntry::new(self, name, backend)
    }

    /// Add an STT enricher called `name`, returning a [`ComponentEntry`] for
    /// its settings.
    #[must_use]
    pub fn stt(
        self,
        name: impl Into<HipStr<'static>>,
        backend: SttBackend,
    ) -> ComponentEntry<SttBackend> {
        ComponentEntry::new(self, name, backend)
    }

    /// Restrict which configured components a caller may reach.
    #[must_use]
    pub fn availability(mut self, availability: Availability) -> Self {
        self.availability = availability;
        self
    }

    /// Narrow language detection to `candidates`, as BCP-47 tags, checked by
    /// [`build`].
    ///
    /// [`build`]: Self::build
    #[must_use]
    pub fn languages<I, S>(mut self, candidates: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.languages = candidates.into_iter().map(Into::into).collect();
        self
    }

    /// Finish the builder, returning the validated deployment it describes.
    ///
    /// Fallible because a `Deployment` is validated by construction: a rate
    /// limit that would never admit a call, or two components in one lineup
    /// sharing a name, is refused here rather than at first use. Most builder
    /// chains cannot produce either, but a caller passing a [`RateLimit`] it
    /// computed can.
    ///
    /// # Errors
    ///
    /// As [`Deployment::try_from_parts`], and [`Configuration`] naming a
    /// language candidate that is not a BCP-47 tag.
    ///
    /// [`Configuration`]: elide::ErrorKind::Configuration
    pub fn build(mut self) -> Result<Deployment> {
        let candidates = self
            .languages
            .into_iter()
            .map(|tag| {
                LanguageTag::parse(tag.clone()).map_err(|err| {
                    elide::Error::configuration(format!(
                        "enrichers.lingua.candidates: `{tag}` is not a valid BCP-47 language tag: {err}"
                    ))
                })
            })
            .collect::<Result<_>>()?;
        self.enrichers.lingua = Lingua { candidates };
        Deployment::try_from_parts(self.recognizers, self.enrichers, self.availability)
    }
}

/// One component mid-construction: its name and backend are set, its optional
/// settings are not.
///
/// Returned by [`DeploymentBuilder::ner`] and its siblings. [`finish`] appends
/// it to its lineup and hands the builder back.
///
/// [`finish`]: Self::finish
#[derive(Debug, Clone)]
pub struct ComponentEntry<B> {
    builder: DeploymentBuilder,
    component: Component<B>,
}

impl<B> ComponentEntry<B> {
    /// Start a component called `name` running `backend`.
    ///
    /// Which lineup it joins is not recorded: the backend type decides it,
    /// since `finish` is implemented once per backend and each impl appends to
    /// one lineup.
    fn new(builder: DeploymentBuilder, name: impl Into<HipStr<'static>>, backend: B) -> Self {
        Self {
            builder,
            component: Component::new(name, backend),
        }
    }

    /// Limit how often this component's backend may be called.
    ///
    /// Delegates to [`Component::with_rate_limit`] rather than setting the
    /// field, so the two authoring paths cannot drift.
    #[must_use]
    pub fn rate_limit(mut self, rate_limit: RateLimit) -> Self {
        self.component = self.component.with_rate_limit(rate_limit);
        self
    }

    /// Place this component in the given deployment-defined families.
    ///
    /// An [`Availability`] or a request's selection can then name a family
    /// instead of listing components one by one.
    ///
    /// Delegates to [`Component::with_tags`], as [`rate_limit`] does.
    ///
    /// [`Availability`]: crate::component::Availability
    /// [`rate_limit`]: Self::rate_limit
    #[must_use]
    pub fn tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<HipStr<'static>>,
    {
        self.component = self.component.with_tags(tags);
        self
    }
}

/// `finish` is written once per backend rather than generically: each appends
/// to a differently-typed `Vec`, and the backend type is what fixes the lineup
/// a component joins.
macro_rules! finish_for {
    ($backend:path, $field:ident, $holder:ident) => {
        impl ComponentEntry<$backend> {
            /// Append this component to its lineup and return to the deployment
            /// builder.
            #[must_use]
            pub fn finish(self) -> DeploymentBuilder {
                let Self {
                    mut builder,
                    component,
                } = self;
                builder.$holder.$field.push(component);
                builder
            }
        }
    };
}

finish_for!(NerBackend, ner, recognizers);
finish_for!(LlmBackend, llm, recognizers);
finish_for!(OcrBackend, ocr, enrichers);
finish_for!(SttBackend, stt, enrichers);

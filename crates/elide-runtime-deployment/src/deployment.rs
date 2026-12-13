//! [`Deployment`]: the whole of what an operator decides once.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::component::{Availability, Enrichers, Recognizers};

/// Everything a deployment decides before any request arrives.
///
/// Plain serde, so this is both the shape a configuration file deserializes
/// into and the value [`builder`] produces. A host loads one at startup and
/// hands it to `elide-runtime-provider` to build the backends it describes.
///
/// Every field defaults, so a deployment states only what it changes: a file
/// configuring one NER backend and nothing else is a complete, valid
/// deployment.
///
/// ## Validated by construction
///
/// Every way to get one runs the same checks: the TOML loaders, the
/// [`builder`], [`try_from_parts`], and deserializing with serde directly. So
/// there is no way to hold a zero rate limit or a duplicated component name as
/// a value.
///
/// The checks cover the document alone. Building a backend's client can still
/// fail, on bad credentials say, and a request can still be refused, as when
/// its selection resolves to several OCR enrichers.
///
/// That is why the fields are not `pub`. A struct literal would be another way
/// in, and the only one that skipped the check.
///
/// The loaders report every failure, a malformed document or a failed check, as
/// [`Configuration`]. Deserializing directly reports a failed check through the
/// deserializer's own error, with the same message. [`from_toml_resolved`]
/// withholds a message that would quote a value expanded from an environment
/// variable.
///
/// [`Configuration`]: elide::ErrorKind::Configuration
/// [`from_toml`]: Self::from_toml
/// [`from_toml_resolved`]: Self::from_toml_resolved
/// [`try_from_parts`]: Self::try_from_parts
/// [`builder`]: Self::builder
#[derive(Debug, Clone, Default)]
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "DeploymentWire")]
#[schemars(
    description = "Everything a deployment decides before any request arrives. A \
    host loads one at startup and builds the backends it describes.\n\n\
    Every field defaults, so a deployment states only what it changes: a file configuring \
    one NER backend and nothing else is complete. A deployment that breaks a rule, such as \
    a zero rate limit or two components in one lineup sharing a name, is refused when it \
    loads, with a message saying which, unless the message would quote a value expanded \
    from an environment variable.\n\n\
    The checks cover the document alone. A backend can still fail to start, on bad \
    credentials say, and a request can still be refused, as when its selection resolves \
    to several OCR enrichers."
)]
pub struct Deployment {
    /// Which components find entities.
    recognizers: Recognizers,
    /// Which components produce the context recognizers read.
    enrichers: Enrichers,
    /// Which of the configured components a caller may reach.
    ///
    /// Defaults to all of them. Narrowing here is the operator's decision and a
    /// request cannot widen it.
    availability: Availability,
}

/// The wire shape: the same fields, before they are checked.
///
/// [`Deployment`] deserializes through it and validates the result. The TOML
/// loaders parse it themselves, so a failed check reads as its own message
/// rather than wrapped in a parse error.
#[derive(Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(rename = "Deployment")]
struct DeploymentWire {
    /// Which components find entities.
    recognizers: Recognizers,
    /// Which components produce the context recognizers read.
    enrichers: Enrichers,
    /// Which of the configured components a caller may reach.
    ///
    /// Defaults to all of them. Narrowing here is the operator's decision and a
    /// request cannot widen it.
    availability: Availability,
}

impl TryFrom<DeploymentWire> for Deployment {
    type Error = elide::Error;

    fn try_from(wire: DeploymentWire) -> elide::Result<Self> {
        Self::try_from_parts(wire.recognizers, wire.enrichers, wire.availability)
    }
}

impl Deployment {
    /// An empty deployment: no components, everything available.
    ///
    /// Valid on its own — elide's built-in pattern recognizers and language
    /// detection need no configuration — so this is the right starting point
    /// for a host that only wants those.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A deployment over already-assembled lineups.
    ///
    /// The fallible counterpart to a struct literal, which this type does not
    /// allow: the parts are checked before they become a `Deployment`, so every
    /// value of this type is one the runtime can build.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] for a rate limit that would never admit a
    /// call, or two components in one lineup sharing a name.
    ///
    /// [`Configuration`]: elide::ErrorKind::Configuration
    pub fn try_from_parts(
        recognizers: Recognizers,
        enrichers: Enrichers,
        availability: Availability,
    ) -> elide::Result<Self> {
        let deployment = Self {
            recognizers,
            enrichers,
            availability,
        };
        deployment.validate()?;
        Ok(deployment)
    }

    /// Which components find entities: the NER and LLM recognizer lineups.
    #[must_use]
    pub fn recognizers(&self) -> &Recognizers {
        &self.recognizers
    }

    /// Which components produce the context recognizers read.
    #[must_use]
    pub fn enrichers(&self) -> &Enrichers {
        &self.enrichers
    }

    /// Which of the configured components a caller may reach.
    #[must_use]
    pub fn availability(&self) -> &Availability {
        &self.availability
    }

    /// Take the lineups apart, for a consumer that builds backends from them.
    ///
    /// Consuming rather than borrowing: `elide-runtime-provider` moves the
    /// lineups into the provider it builds, and cloning them to do that would
    /// copy every configured component.
    #[must_use]
    pub fn into_parts(self) -> (Recognizers, Enrichers, Availability) {
        (self.recognizers, self.enrichers, self.availability)
    }

    /// Start building a deployment in code with a [`DeploymentBuilder`].
    ///
    /// The counterpart to deserializing one. Both produce the same value, so a
    /// host can start from a file and override in code, or skip files entirely.
    ///
    /// [`DeploymentBuilder`]: crate::DeploymentBuilder
    #[must_use]
    pub fn builder() -> crate::DeploymentBuilder {
        crate::DeploymentBuilder::new()
    }

    /// Read a deployment from a TOML document, expanding its `${VAR}`
    /// references.
    ///
    /// The usual loader. References in its string values expand against the
    /// process environment: a deployment file names its secrets instead of
    /// holding them, so the file itself can live wherever the configuration
    /// does while the credentials come from the environment.
    ///
    /// The document is parsed before anything is expanded, so a variable only
    /// ever fills the string it appears in: it cannot add or override
    /// configuration, whatever it holds. `$${VAR}` writes the text `${VAR}`
    /// itself.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] if the document is not well-formed TOML or
    /// does not match this schema, references an environment variable the
    /// process does not have, interpolates malformedly, or describes something
    /// the runtime cannot build. The message says which, and where in the
    /// document.
    ///
    /// [`Configuration`]: elide::ErrorKind::Configuration
    pub fn from_toml(source: &str) -> elide::Result<Self> {
        Self::from_toml_resolved(source, |key| std::env::var(key).ok())
    }

    /// Read a deployment from a TOML document, resolving `${VAR}` through
    /// `lookup`.
    ///
    /// The process environment is not consulted. For a host whose secrets do
    /// not live in environment variables, and for testing a file without
    /// mutating the process environment.
    ///
    /// # Errors
    ///
    /// As [`from_toml`], a missing variable being one `lookup` returns `None`
    /// for.
    ///
    /// [`from_toml`]: Self::from_toml
    pub fn from_toml_resolved(
        source: &str,
        lookup: impl FnMut(&str) -> Option<String>,
    ) -> elide::Result<Self> {
        crate::load::from_toml(source, lookup, |wire: DeploymentWire| Self::try_from(wire))
    }

    /// Check this deployment describes something the runtime can build.
    ///
    /// Run on every way a `Deployment` comes to be, so it is not public: no
    /// value of this type can fail it.
    ///
    /// What it catches is the configuration that parses but cannot run: a rate
    /// limit that would never admit a call, or two components in one lineup
    /// sharing a name — which an allowlist could not tell apart, and whose
    /// detections would be attributed to whichever happened to be first.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] naming the component and field at fault.
    ///
    /// [`Configuration`]: elide::ErrorKind::Configuration
    fn validate(&self) -> elide::Result<()> {
        for component in &self.recognizers.ner {
            component.validate()?;
        }
        for component in &self.recognizers.llm {
            component.validate()?;
            // An LLM recognizer attached to no modality never runs,
            // which reads as configured but undetected.
            if component.backend.modalities.is_empty() {
                return Err(elide::Error::configuration(format!(
                    "recognizers.llm: `{}` declares empty `modalities`; add at least one \
                     modality or remove the recognizer",
                    component.name,
                )));
            }
        }
        for component in &self.enrichers.ocr {
            component.validate()?;
        }
        for component in &self.enrichers.stt {
            component.validate()?;
        }

        duplicate_names(
            "recognizers.ner",
            self.recognizers.ner.iter().map(|c| c.name.as_str()),
        )?;
        duplicate_names(
            "recognizers.llm",
            self.recognizers.llm.iter().map(|c| c.name.as_str()),
        )?;
        duplicate_names(
            "enrichers.ocr",
            self.enrichers.ocr.iter().map(|c| c.name.as_str()),
        )?;
        duplicate_names(
            "enrichers.stt",
            self.enrichers.stt.iter().map(|c| c.name.as_str()),
        )?;
        Ok(())
    }
}

/// Refuse a lineup with a repeated name.
///
/// A request's allowlist selects by name, so two components sharing one are
/// indistinguishable to a caller — and every detection from either is
/// attributed to the same name on the audit trail.
fn duplicate_names<'a>(lineup: &str, names: impl Iterator<Item = &'a str>) -> elide::Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    for name in names {
        if !seen.insert(name) {
            return Err(elide::Error::configuration(format!(
                "{lineup}: two components are both called `{name}`. A request selects components by name, so the duplicate could never be reached and its detections would be attributed to the other."
            )));
        }
    }
    Ok(())
}

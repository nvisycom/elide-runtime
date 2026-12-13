//! [`Engine`]: stateless redaction over [`elide`].
//!
//! Its only long-lived state is a [`Provider`]: the deployment's configuration,
//! already built. It owns the [`FormatRegistry`] documents decode through and
//! the recognizer and enricher lineups. [`Engine`] clones cheaply (`Arc` under
//! the hood).
//!
//! ## Per-document verbs
//!
//! - [`analyze`] decodes raw bytes, runs detection, and projects the report —
//!   body and every container part — onto a [`PendingReport`]. In the
//!   [`analyze` module], with its re-run counterpart.
//! - [`anonymize`] decodes those bytes again, layers the policy set onto each
//!   modality's anonymizer, and returns the re-encoded [`Document`]. In the
//!   [`anonymize` module].
//!
//! Both build a fresh [`Orchestrator`] per call: a small map of trait objects
//! keyed by modality `TypeId`. Building per call is what lets policies
//! re-resolve per document without mutating shared state.
//!
//! The rest is what the verbs lean on, one subject per module: [`decode`]
//! resolves bytes and a codec into addressable content, [`components`] lists
//! what the engine registered, and [`hidden`] previews hidden content and the
//! removals anonymize redacts by. A [`PendingReport`] reads back from
//! serialized form through [`Schema::read`], as elide's own stored values do.
//!
//! ## What may change between the two calls
//!
//! Recognition inputs have two owners, and the split decides what may change
//! between the calls. Policies bring the scopes and the rules, re-compiled
//! afresh each call, so governance stays live: edit a policy in the gap and it
//! takes effect. Everything the caller asserted about *this* run travels on the
//! pending report instead — languages, jurisdictions and tags on
//! [`Replay::context`], the labels the request introduced on
//! [`Replay::recognition`] — because a caller re-supplies policies but not the
//! request, and anonymize must compile against the vocabulary analyze detected
//! with.
//!
//! Hosts hold the [`PendingReport`] between the two calls however they see fit
//! — in memory, a run store, a reviewer UI — and hand it back with any reviewer
//! decisions folded in.
//!
//! [`PendingReport`]: crate::PendingReport
//! [`Replay::context`]: crate::Replay::context
//! [`Replay::recognition`]: crate::Replay::recognition
//! [`FormatRegistry`]: elide::codec::FormatRegistry
//! [`Orchestrator`]: elide::Orchestrator
//! [`Provider`]: elide_runtime_provider::Provider
//! [`Schema::read`]: elide::schema::Schema::read
//! [`analyze`]: Engine::analyze
//! [`analyze` module]: mod@analyze
//! [`anonymize`]: Engine::anonymize
//! [`Document`]: crate::file::Document
//! [`anonymize` module]: mod@anonymize
//! [`decode`]: mod@decode
//! [`components`]: mod@components
//! [`hidden`]: mod@hidden

mod analyze;
mod anonymize;
mod components;
mod decode;
mod hidden;

use elide_runtime_provider::Provider;

pub use self::analyze::AnalyzedDocument;
pub use self::anonymize::{AnonymizeRequest, AnonymizedDocument};
pub use self::components::{RegisteredComponent, RegisteredComponents};

/// Stateless redaction over [`elide`], cheap to clone.
///
/// Wraps a [`Provider`] — the codec registry and the deployment's recognizer
/// and enricher lineups — with the two verbs that run documents through it.
#[derive(Debug, Clone)]
pub struct Engine {
    provider: Provider,
}

impl Engine {
    /// An engine over `provider`'s configuration.
    ///
    /// A [`Provider`] holds what a deployment decides once; an engine adds the
    /// verbs that run documents through it. One provider can back many engines,
    /// and cloning either is cheap.
    #[must_use]
    pub fn new(provider: Provider) -> Self {
        Self { provider }
    }

    /// The configuration this engine runs on: its codecs and lineups.
    #[must_use]
    pub fn provider(&self) -> &Provider {
        &self.provider
    }

    /// Every recognizer and enricher this engine has registered, each lineup in
    /// configuration order.
    #[must_use]
    pub fn components(&self) -> RegisteredComponents {
        let recognizers = self.provider.recognizers();
        let enrichers = self.provider.enrichers();
        RegisteredComponents {
            ner: recognizers.ner.iter().map(Into::into).collect(),
            llm: recognizers.llm.iter().map(Into::into).collect(),
            ocr: enrichers.ocr.iter().map(Into::into).collect(),
            stt: enrichers.stt.iter().map(Into::into).collect(),
        }
    }
}

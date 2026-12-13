//! [`Provider`]: a deployment's configuration, ready to build orchestrators
//! from.
//!
//! Configuration is parsed once; an [`Orchestrator`] is built per request,
//! because it carries request data — the policies in force, the caller's scope,
//! a correlation id — that no deployment-wide value could hold. What the
//! provider holds is the half that does not change between requests: the codec
//! registry, the recognizer and enricher lineups, what a caller may select from
//! them, and any client that had to be built ahead of time. A key is the
//! caller's, so it arrives with the request instead.
//!
//! Build one provider for the life of the process and clone it to each worker.

mod clients;

#[cfg(feature = "google-document-ai")]
pub(crate) use self::clients::Clients;
mod codec;
mod key;
mod pass;
mod request;

use std::collections::HashSet;
use std::sync::Arc;

use elide::codec::FormatRegistry;
use elide::report::Report;
use elide::{Orchestrator, Result};
use elide_runtime_deployment::Deployment;
use elide_runtime_deployment::component::{
    Availability, ComponentSelection, Enrichers, Recognizers,
};
use uuid::Uuid;

pub use self::codec::CodecParams;
pub use self::key::KeyConfig;
pub use self::pass::Pass;
pub use self::request::RequestContext;
use crate::detect::analyzers;
use crate::redact::anonymizers;

/// A deployment's configuration, ready to build orchestrators from.
///
/// Cheap to clone: one [`Arc`] around the whole configuration, so a host hands
/// a clone to each worker rather than rebuilding it, and a clone costs one
/// refcount rather than one per field.
#[derive(Debug, Clone)]
pub struct Provider {
    inner: Arc<ProviderInner>,
}

/// The configuration a [`Provider`] shares between its clones.
///
/// Behind one [`Arc`] rather than an `Arc` per field: these are decided
/// together at startup, read together on every request, and never change
/// independently, so they are one value.
#[derive(Debug)]
pub(crate) struct ProviderInner {
    /// The codec registry documents decode through.
    pub(crate) formats: FormatRegistry,
    /// The recognizer lineups.
    pub(crate) recognizers: Recognizers,
    /// The enricher lineups.
    pub(crate) enrichers: Enrichers,
    /// Clients that had to be built before any request arrived.
    ///
    /// Empty unless the deployment names a backend whose client cannot be
    /// constructed in a synchronous per-request compile; see [`clients`].
    ///
    /// [`clients`]: mod@clients
    #[cfg_attr(
        not(feature = "google-document-ai"),
        expect(dead_code, reason = "only an async backend's client is kept here")
    )]
    pub(crate) clients: clients::Clients,
    /// Which of those components a caller through this provider may run. Fixed
    /// here rather than per request: it is a property of who is calling, not of
    /// the document.
    pub(crate) availability: Availability,
}

impl Provider {
    /// Build the provider a [`Deployment`] describes.
    ///
    /// The usual path: a host loads a deployment — from TOML, from its own
    /// database, or built in code — and this turns it into the backends it
    /// names. The availability the deployment declares comes along, so an
    /// operator's restriction is stated where the deployment is described
    /// rather than applied as a separate step afterwards.
    ///
    /// Infallible: every `Deployment` is validated as it comes to be, however
    /// it was made, so there is nothing left to refuse here.
    #[must_use]
    pub fn new(deployment: Deployment) -> Self {
        Self::from_parts(deployment, clients::Clients::default())
    }

    /// Build the provider a [`Deployment`] describes, awaiting any backend
    /// client built asynchronously.
    ///
    /// Use this instead of [`new`] when the deployment may name Google Cloud
    /// Document AI, whose client builder is `async`. For every other deployment
    /// it does the same thing and the `await` returns immediately.
    ///
    /// A deployment naming such a backend and built through [`new`] is refused
    /// at request compile rather than silently skipping the enricher.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] if a client cannot be built.
    ///
    /// [`new`]: Self::new
    /// [`Configuration`]: elide::ErrorKind::Configuration
    pub async fn try_new(deployment: Deployment) -> Result<Self> {
        let clients = clients::Clients::build(deployment.enrichers()).await?;
        Ok(Self::from_parts(deployment, clients))
    }

    /// The provider over `deployment`, with the clients built for it.
    fn from_parts(deployment: Deployment, clients: clients::Clients) -> Self {
        let (recognizers, enrichers, availability) = deployment.into_parts();
        Self {
            inner: Arc::new(ProviderInner {
                formats: FormatRegistry::with_builtin(),
                recognizers,
                enrichers,
                availability,
                clients,
            }),
        }
    }

    /// The codec registry documents are decoded through.
    #[must_use]
    pub fn formats(&self) -> &FormatRegistry {
        &self.inner.formats
    }

    /// The recognizer lineups this provider was configured with.
    #[must_use]
    pub fn recognizers(&self) -> &Recognizers {
        &self.inner.recognizers
    }

    /// The enricher lineups this provider was configured with.
    #[must_use]
    pub fn enrichers(&self) -> &Enrichers {
        &self.inner.enrichers
    }
}

impl Provider {
    /// Build an [`Orchestrator`] for the analyze path, over the components
    /// `selection` runs.
    ///
    /// It compiles every per-modality analyzer for those components, wires
    /// empty anonymizers (analyze doesn't run redaction), and stamps the pass's
    /// [`Scope`]. The pass's [`catalog`] drives recognizer dispatch and
    /// tag-based selector matching.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] if the selection names a component that does
    /// not exist or narrows every recognizer away, if an enricher lineup
    /// resolves to more than one component, or if a backend cannot be built;
    /// and [`CapabilityUnavailable`] if the selection names a component this
    /// deployment withholds.
    ///
    /// [`Scope`]: elide::recognition::Scope
    /// [`catalog`]: Pass::catalog
    /// [`Configuration`]: elide::ErrorKind::Configuration
    /// [`CapabilityUnavailable`]: elide::ErrorKind::CapabilityUnavailable
    pub fn analyze_orchestrator(
        &self,
        pass: &Pass<'_>,
        selection: &ComponentSelection,
    ) -> Result<Orchestrator> {
        Ok(analyzers(&self.inner, pass.recognition(), selection)?
            .with_registry(self.inner.formats.clone())
            .with_scope(pass.scope()))
    }

    /// Build an [`Orchestrator`] for the anonymize path, from the pass's
    /// policies.
    ///
    /// It wires those policies onto every modality's anonymizer. Only the
    /// anonymizer half of each modality is built: recognition already ran at
    /// analyze, so [`with_anonymizer`] defaults the analyzer rather than us
    /// constructing four that never see a document.
    ///
    /// `removed` is the flagged hidden content the review decided goes: the
    /// anonymizers remove those items and keep every other flagged one whole.
    /// `key` is what `HmacHash` and `Encrypt` resolve through.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] if an operator cannot be built, such as
    /// `HmacHash` with no `key`.
    ///
    /// [`with_anonymizer`]: Orchestrator::with_anonymizer
    /// [`Configuration`]: elide::ErrorKind::Configuration
    pub fn anonymize_orchestrator(
        &self,
        pass: &Pass<'_>,
        removed: &Arc<HashSet<Uuid>>,
        key: Option<&KeyConfig>,
    ) -> Result<Orchestrator> {
        let orchestrator = anonymizers(
            pass.catalog(),
            pass.policies(),
            removed,
            key.map(KeyConfig::build),
        )?;
        Ok(orchestrator
            .with_registry(self.inner.formats.clone())
            .with_scope(pass.scope()))
    }

    /// Record each entity's operator *pick* onto its trail, without applying
    /// anything.
    ///
    /// Runs at the end of analyze so the returned pending report answers "what
    /// would happen to this entity, and why" before a reviewer decides
    /// anything. Each covered entity gains a [`Selected`] event naming the
    /// operator, the rule that matched it, and the policy's own rationale.
    ///
    /// Without this a reviewer sees only *that* an entity was detected, never
    /// what is about to happen to it: the pick would first appear after apply,
    /// when the document is already redacted.
    ///
    /// `removed` is the flagged hidden content the review decided goes, as for
    /// [`anonymize_orchestrator`].
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`], and records nothing, if an operator cannot be
    /// built, such as `HmacHash` with no [`KeyProvider`]. Informational: a pick
    /// only names the operator that *would* run, so a caller on the analyze
    /// path may carry on, and the same policy fails again at anonymize where
    /// the operator runs.
    ///
    /// [`KeyProvider`]: elide::redaction::operators::KeyProvider
    /// [`Selected`]: elide::audit::AuditKind::Selected
    /// [`anonymize_orchestrator`]: Self::anonymize_orchestrator
    /// [`Configuration`]: elide::ErrorKind::Configuration
    pub fn record_picks(
        &self,
        pass: &Pass<'_>,
        removed: &Arc<HashSet<Uuid>>,
        report: &mut Report,
    ) -> Result<()> {
        // The same anonymizers anonymize builds, minus the key, so
        // the plan a reviewer sees is the plan that runs.
        anonymizers(pass.catalog(), pass.policies(), removed, None)?
            .with_scope(pass.scope())
            .pick(report)
    }
}

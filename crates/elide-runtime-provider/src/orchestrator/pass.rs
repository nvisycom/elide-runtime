//! [`Pass`]: one pass over one document, as the provider compiles it.

use elide::Result;
use elide::entity::LabelCatalog;
use elide::recognition::Scope;
use elide_runtime_core::DocumentContext;
use elide_runtime_governance::compile_catalog;
use elide_runtime_governance::policy::Policy;
use elide_runtime_governance::recognition::Recognition;
use uuid::Uuid;

/// One pass over one document: its policies, context, and label catalog.
///
/// The policies are what it applies, the context what the caller asserted about
/// the document, and the catalog the labels those compile to.
///
/// What every per-request [`Provider`] method compiles against. Analyze builds
/// one from the request; anonymize from the pending report analyze wrote, so
/// both passes compile the same vocabulary.
///
/// Validated by construction: [`new`] compiles the catalog, so a pass that
/// exists is one whose policies and vocabularies were accepted, and every
/// method reading it shares the one catalog rather than compiling its own.
///
/// [`Provider`]: super::Provider
/// [`new`]: Self::new
#[derive(Debug, Clone)]
pub struct Pass<'a> {
    policies: &'a [Policy],
    context: &'a DocumentContext,
    recognition: &'a [Recognition],
    correlation_id: Uuid,
    catalog: LabelCatalog,
}

impl<'a> Pass<'a> {
    /// A pass applying `policies` to a document the caller describes by
    /// `context`.
    ///
    /// It detects the labels `recognition` introduces as well as elide's own,
    /// and is traced under `correlation_id`.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] if the policies or vocabularies are refused;
    /// see [`compile_catalog`].
    ///
    /// [`Configuration`]: elide::ErrorKind::Configuration
    pub fn new(
        policies: &'a [Policy],
        context: &'a DocumentContext,
        recognition: &'a [Recognition],
        correlation_id: Uuid,
    ) -> Result<Self> {
        Ok(Self {
            policies,
            context,
            recognition,
            correlation_id,
            catalog: compile_catalog(policies, recognition)?,
        })
    }

    /// The policies this pass applies, in the order the caller gave them.
    #[must_use]
    pub fn policies(&self) -> &'a [Policy] {
        self.policies
    }

    /// What the caller asserts about the document: languages, jurisdictions,
    /// free-form classification.
    #[must_use]
    pub fn context(&self) -> &'a DocumentContext {
        self.context
    }

    /// The vocabularies the request introduces beyond the shipped set.
    #[must_use]
    pub fn recognition(&self) -> &'a [Recognition] {
        self.recognition
    }

    /// The document's id, tagging the pass's tracing spans.
    #[must_use]
    pub fn correlation_id(&self) -> Uuid {
        self.correlation_id
    }

    /// The label catalog this pass detects and selects against.
    ///
    /// It holds every policy's scopes and every vocabulary's labels, compiled
    /// once when the pass was made.
    #[must_use]
    pub fn catalog(&self) -> &LabelCatalog {
        &self.catalog
    }

    /// The elide [`Scope`] this pass runs under: the caller's assertions, the
    /// catalog, and the correlation id.
    pub(crate) fn scope(&self) -> Scope {
        let context = self.context;
        Scope::new()
            .with_languages(context.languages.iter().cloned())
            .with_countries(context.countries.iter().copied())
            .with_metadata(context.metadata.clone())
            .with_catalog(self.catalog.clone())
            .with_correlation_id(self.correlation_id)
    }
}

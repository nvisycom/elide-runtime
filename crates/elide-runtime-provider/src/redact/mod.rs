//! Redaction: which entities to hide, and how.
//!
//! Compiles a [`elide_runtime_governance::policy::Policy`] set into an
//! [`Anonymizer`] per modality at request time.
//!
//! Mirrors [`crate::detect`], which does the same for the other direction:
//! where recognition finds entities, this hides them. The asymmetry is where
//! the configuration comes from — recognition's is deployment-owned and wired
//! once at startup, redaction's arrives per request as policies.
//!
//! Policy specs are serializable and modality-agnostic; elide's
//! [`Anonymizer`]`<M>` is a runtime, modality-typed value that drives actual
//! redaction. This module bridges the two: it walks every rule in precedence
//! order, builds the matching elide operator from the spec, and attaches it to
//! the anonymizer with a predicate built from the rule's own.
//!
//! ## Layout
//!
//! - `text` and `tabular` take the text redactions (Remove, Keep, Replace,
//!   Mask, Hash, HmacHash, Encrypt, Fake, Pseudonymize, Truncate, Clamp,
//!   GeneralizeDate), and tabular adds the structural DropRow and DropColumn.
//! - `image` takes the image redactions (Cover, Keep, Blur, Pixelate).
//! - `audio` takes the audio redactions (Remove, Keep, Cover, Beep).
//! - Metadata has no redactions of its own: a finding there goes with the
//!   hidden-content field it sits in.
//!
//! Policies attach in the order given, each policy's rules in the order
//! declared, and the first rule matching an entity wins. Every policy's
//! `fallback` with an arm for the modality attaches after every policy's rules,
//! so one policy's catch-all never shadows another's specific rule. Each rule
//! carries the attribution of the policy and rule it came from, which elide
//! stamps onto the trail when it fires.
//!
//! [`Anonymizer`]: elide::redaction::Anonymizer

use std::collections::HashSet;
use std::sync::Arc;

mod audio;
mod dispatch;
mod hidden;
mod image;
mod operator;
mod selector;
mod tabular;
mod text;

use elide::entity::LabelCatalog;
use elide::modality::Modality;
use elide::modality::audio::Audio;
use elide::modality::image::Image;
use elide::modality::metadata::Metadata;
use elide::modality::tabular::Tabular;
use elide::modality::text::Text;
use elide::redaction::operators::{Keep, KeyProvider, Remove};
use elide::redaction::{Anonymizer, Attribution, Operator, Rule};
use elide::{Orchestrator, Result};
use elide_runtime_governance::policy::Policy;
use uuid::Uuid;

use self::audio::attach_policies_audio;
pub use self::hidden::hidden_content_policy;
use self::image::attach_policies_image;
use self::operator::text::TextOperatorContext;
use self::selector::Scoped;
use self::tabular::attach_policies_tabular;
use self::text::attach_policies_text;

/// An [`Orchestrator`] that can redact every modality, built from the
/// `policies` this request submitted and the flagged hidden content it
/// `removed`.
///
/// The mirror of [`analyzers`], and the asymmetry is where the configuration
/// comes from: recognition's lineups are deployment-owned and wired once, while
/// redaction's arrive per request as policies.
///
/// Only the anonymizer half is set. Recognition already ran, so
/// `with_anonymizer` leaves each analyzer at its default rather than building
/// ones that never see a document. The caller adds the [`FormatRegistry`] and
/// the per-request [`Scope`].
///
/// A pick pass at analyze builds the same thing with no `key`: a pick only
/// names the operator that *would* run, so the plan a reviewer sees is the one
/// anonymize applies.
///
/// # Errors
///
/// Returns [`Configuration`] if a policy names an operator that cannot be
/// compiled — an `HmacHash` or `Encrypt` with no `key`, say, or a selector
/// naming a label the catalog does not carry.
///
/// [`analyzers`]: crate::detect::analyzers
/// [`FormatRegistry`]: elide::codec::FormatRegistry
/// [`Scope`]: elide::recognition::Scope
/// [`Configuration`]: elide::ErrorKind::Configuration
pub(crate) fn anonymizers(
    catalog: &LabelCatalog,
    policies: &[Policy],
    removed: &Arc<HashSet<Uuid>>,
    key: Option<Arc<dyn KeyProvider>>,
) -> Result<Orchestrator> {
    // Fresh per-request text-operator context. Pseudonym vaults
    // materialize per-policy on first access, so two policies
    // pseudonymising the same entity do not share a surrogate
    // namespace.
    let text_ctx = TextOperatorContext::new(key);
    let policies = Scoped::all(policies);
    let policies = policies.as_slice();

    let text = attach_policies_text(start(catalog, removed), policies, &text_ctx)?;
    let tabular = attach_policies_tabular(bare(catalog), policies, &text_ctx)?;
    let image = attach_policies_image(bare(catalog), policies)?;
    let audio = attach_policies_audio(bare(catalog), policies)?;
    // Policies have no metadata arm: a field is hidden content,
    // removed or kept whole by the plan, which keeps what lies inside
    // a kept field. What is left is a finding inside a removed
    // field's value, so it goes with the field.
    let metadata = start::<Metadata>(catalog, removed).with(Rule::fallback(Remove));

    Ok(Orchestrator::new()
        .with_anonymizer::<Text>(text)
        .with_anonymizer::<Tabular>(tabular)
        .with_anonymizer::<Image>(image)
        .with_anonymizer::<Audio>(audio)
        .with_anonymizer::<Metadata>(metadata))
}

/// An anonymizer knowing the request's label vocabulary and the two
/// hidden-content rules, and no policies yet: where a text or metadata
/// anonymizer starts.
///
/// A flagged item in `removed` is removed, and every other flagged item kept.
/// Both come first, so no policy rule reaches a flagged item: hidden content is
/// removed or kept whole, never masked or replaced. Which items go is the
/// review's decision; this only turns it into rules.
fn start<M>(catalog: &LabelCatalog, removed: &Arc<HashSet<Uuid>>) -> Anonymizer<M>
where
    M: Modality + 'static,
    Remove: Operator<M>,
    Keep: Operator<M>,
{
    let removed = Arc::clone(removed);
    bare(catalog).with_multiple([
        Rule::predicate(
            move |cx| cx.entity.audit().is_flagged() && removed.contains(&cx.entity.id()),
            Remove,
        )
        .because(Attribution::freeform("hidden-content-removed")),
        Rule::predicate(|cx| cx.entity.audit().is_flagged(), Keep)
            .because(Attribution::freeform("hidden-content-kept")),
    ])
}

/// An anonymizer knowing the request's label vocabulary, and no rules yet:
/// where a tabular, image, or audio anonymizer starts.
///
/// Those streams flag no hidden content, so the plan has nothing for them.
fn bare<M: Modality + 'static>(catalog: &LabelCatalog) -> Anonymizer<M> {
    Anonymizer::<M>::new().with_catalog(catalog.clone())
}

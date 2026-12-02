//! Analyze → anonymize bridge: what [`Engine::analyze`] returns,
//! what [`Engine::anonymize`] accepts, and what it returns.
//!
//! Reviewer decisions land on the report itself: an added entity, a
//! corrected one, a suppressed one. They travel with the audit
//! because they are part of what analysis found, as amended.
//!
//! Hosts hold an [`Audit`] between the two passes and may persist
//! it however they like: serialize it directly, keep its
//! [`digest`](Audit::digest) where its carrier cannot change it, and
//! read it back against that digest with
//! [`Schema::read`](elide::schema::Schema::read), as they would a
//! report: an audit is an elide [`Stored`](elide::schema::Stored)
//! value.
//!
//! The enrichment content an analysis produced — an image's OCR
//! layout, an audio clip's transcript — is *not* on the audit. It
//! rides beside it in [`Analyzed`], so an audit stays references
//! and decisions while the content a re-run needs is persisted
//! (and governed) separately.
//!
//! Anonymize consumes the audit and returns [`Anonymized`]: the
//! redacted document, elide's [`AppliedReport`], the read-only
//! record of what was redacted, and the [`Certificate`] to hand
//! over with the document. What was reviewed and what was redacted
//! are separate values with separate digests, so an audit's digest
//! holds from analyze to anonymize.
//!
//! [`Certificate`]: crate::Certificate
//! [`Engine::analyze`]: crate::Engine::analyze
//! [`Engine::anonymize`]: crate::Engine::anonymize

#[cfg(feature = "audit-csv")]
mod csv;
mod registered;
mod stored;

use elide::audit::{AuditHash, AuditKindTag};
use elide::report::{AppliedReport, Artifacts, PartEntity, Report};
use elide_runtime_governance::recognition::Recognition;
use elide_runtime_provider::{CodecParams, DocumentContext};
use schemars::JsonSchema;
use serde::Serialize;
use uuid::Uuid;

pub use self::registered::{RegisteredComponent, RegisteredComponents};
use crate::Certificate;
use crate::file::{Document, Sha256};

/// What [`Engine::analyze`] produced: the [`Audit`] and, beside
/// it, the enrichment content the pass extracted.
///
/// The two are separate because they are governed differently. An
/// [`Audit`] is references and decisions — entity locations plus
/// their provenance — and carries no content of its own, so it is
/// safe to hand around, log, and export. [`Artifacts`] are the
/// opposite: an OCR layout or a transcript *is* the source text,
/// so a recording's transcript is as sensitive as the recording.
/// Keeping it out of the audit means serializing an audit can
/// never leak the document's content by accident; a caller that
/// wants the artifacts persists them deliberately.
///
/// Persist both to re-detect after a review gap without paying for
/// OCR/STT twice — see [`Engine::re_analyze`].
///
/// [`Engine::analyze`]: crate::Engine::analyze
/// [`Engine::re_analyze`]: crate::Engine::re_analyze
pub struct Analyzed {
    /// What detection found, and what the policies would do about
    /// it: the reviewable half.
    pub audit: Audit,
    /// The enrichment the pass extracted — an image's OCR layout,
    /// an audio clip's transcript. Empty for a document whose
    /// modality needs no enrichment (text, tabular).
    ///
    /// Carries document content: govern it as you would the
    /// document itself.
    pub artifacts: Artifacts,
}

/// What [`Engine::anonymize`] produced: the redacted document, the
/// record of what was redacted, and the certificate to hand over
/// with the document.
///
/// The record is elide's [`AppliedReport`]: every entity's trail
/// ending in the redaction that ran on it, read-only so it is never
/// reviewed or applied again. Keep its
/// [`digest`](AppliedReport::digest), and read a stored one back
/// with [`Schema::read`](elide::schema::Schema::read).
///
/// [`Engine::anonymize`]: crate::Engine::anonymize
pub struct Anonymized {
    /// The document, redacted and re-encoded in its own format.
    pub document: Document,
    /// What was redacted, and by which operator under which rule.
    pub report: AppliedReport,
    /// What was withheld and why, the files read and written, and
    /// the policies it ran under: the record to hand over with the
    /// redacted document, holding none of what it withheld.
    pub certificate: Certificate,
}

/// What detection found in one document.
///
/// Wraps elide's [`Report`] with what anonymize replays and elide
/// does not model: the recognition [`DocumentContext`] the entities
/// were scored against, the vocabularies the request introduced, and
/// how the document decoded.
///
/// Reviewer edits are not here. They are the caller's own input,
/// applied to the report before anonymize
/// ([`EditSet::apply`](crate::review::EditSet::apply)), so an audit
/// carries what analysis found *as amended* rather than the
/// amendments themselves.
///
/// # Serialization
///
/// [`Serialize`] but deliberately **not** `Deserialize`: reading
/// one back checks it against its digest, so it returns through
/// [`Schema::read`], which takes the digest it had when written,
/// and the registry its report's modalities are read under.
/// [`Schema::json_schema`] describes its wire form under that
/// registry; its `JsonSchema` describes it under
/// [`Schema::builtin`]. Both are the same derived schema, but for
/// the report's modalities.
///
/// [`Report`]: elide::report::Report
/// [`Schema::read`]: elide::schema::Schema::read
/// [`Schema::json_schema`]: elide::schema::Schema::json_schema
/// [`Schema::builtin`]: elide::schema::Schema::builtin
#[derive(Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct Audit {
    /// The detections: elide's own report, every document and the
    /// parts nested in one, each entity carrying its provenance
    /// chain.
    ///
    /// Read it through [`Report::parts`] and change it only through a
    /// review: [`EditSet::apply`] records each reviewer decision on
    /// the entities it touches.
    ///
    /// [`Report`]: elide::report::Report
    /// [`Report::parts`]: elide::report::Report::parts
    /// [`EditSet::apply`]: crate::review::EditSet::apply
    #[schemars(schema_with = "stored::builtin_report")]
    pub report: Report,
    /// The digest of the file analyzed.
    ///
    /// [`Engine::anonymize`] refuses a file that does not match:
    /// the report's entities sit at offsets into these bytes, and on
    /// any others they would land on different content. It is also
    /// the source digest a [`Certificate`] vouches for.
    ///
    /// [`Certificate`]: crate::Certificate
    /// [`Engine::anonymize`]: crate::Engine::anonymize
    pub source: Sha256,
    /// What the caller asserted when this document was analyzed:
    /// languages, jurisdictions, document tags.
    ///
    /// Carried back so [`Engine::anonymize`] runs under the same
    /// assertions analyze did, without the caller re-passing them.
    ///
    /// [`Engine::anonymize`]: crate::Engine::anonymize
    pub context: DocumentContext,
    /// The vocabularies this request introduced: labels elide does
    /// not ship, and how they were found.
    ///
    /// Carried back for the same reason [`context`] is. Anonymize
    /// compiles its catalog afresh, and a custom label missing
    /// from it resolves to nothing — the entity would be detected
    /// and then silently not redacted.
    ///
    /// [`context`]: Audit::context
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recognition: Vec<Recognition>,
    /// How this document was decoded when it was analyzed.
    ///
    /// Carried back so anonymize decodes identically: the entity
    /// offsets below are stored against the first decode, and a
    /// differently-rendered second one would not line up.
    pub codec: CodecParams,
}

impl Audit {
    /// A digest of the whole audit: the report, with every entity's
    /// trail, the file it was read from, and what the request
    /// asserted about it.
    ///
    /// What [`Schema::read`](elide::schema::Schema::read) checks an
    /// audit against when it is read back. Keep it where the audit's
    /// carrier cannot change it: on the side that wrote the audit,
    /// in a write-once store, or signed with a key the deployment
    /// holds. The source digest, context, vocabularies and decode
    /// settings are covered as well as the report, since anonymize
    /// acts on each.
    ///
    /// Changes when the report does, so take it again after
    /// applying a review.
    #[must_use]
    pub fn digest(&self) -> AuditHash {
        elide::schema::digest(self)
    }

    /// Entities no policy acted on, by modality and label: a preview,
    /// read on the audit analyze returns.
    ///
    /// An entity here was detected, was not suppressed by a
    /// reviewer, and no operator was even *picked* for it — so it
    /// survives into the output with nothing recording why. The
    /// usual cause is a policy whose rules name an operator for one
    /// modality and not the entity's: the rule matches, attaches
    /// nothing, and the value passes through unredacted.
    ///
    /// Keyed on the absence of a [`Selected`] event rather than a
    /// redaction, so an operator that deliberately kept a value
    /// (`Keep`) does not read as a gap — it was chosen.
    ///
    /// Empty after a pass that covered everything it found. Analyze
    /// picks for every detection a policy covers; an entity a
    /// reviewer adds is picked only when anonymize runs, so it reads
    /// here until then. What passed through a finished anonymize is
    /// the applied report's
    /// [certificate](elide::report::AppliedReport::certificate):
    /// each finding it discloses as [`Unmatched`].
    ///
    /// [`Selected`]: elide::audit::AuditKind::Selected
    /// [`Unmatched`]: elide::certificate::Disclosure::Unmatched
    #[must_use]
    pub fn unhandled(&self) -> Vec<Unhandled> {
        // The part tree alone, every modality and container part: a
        // DOCX's embedded image is exactly the place a text-only
        // policy leaves something behind. The sole document is itself
        // a depth-1 part, so reading it as well would report every
        // entity of a single-document report twice.
        self.report
            .parts()
            .entities()
            .filter(|PartEntity { entity, .. }| {
                // The pick on the entity's line, not anywhere in its
                // trail: one an absorbed detection carried in is not
                // what the entity is picked for now.
                !entity.is_suppressed()
                    && !entity
                        .line()
                        .any(|event| event.tag() == AuditKindTag::Selected)
            })
            .map(
                |PartEntity {
                     modality, entity, ..
                 }| Unhandled {
                    entity_id: entity.id(),
                    modality,
                    label: entity.label().as_str().to_owned(),
                },
            )
            .collect()
    }
}

/// One detection no policy acted on. See
/// [`Audit::unhandled`](Audit::unhandled).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unhandled {
    /// The entity that survived.
    pub entity_id: Uuid,
    /// The modality it belongs to.
    pub modality: &'static str,
    /// What it was detected as.
    pub label: String,
}

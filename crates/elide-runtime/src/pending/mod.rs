//! [`PendingReport`]: what analyze found in one document, held by the host
//! between [`Engine::analyze`] and [`Engine::anonymize`].
//!
//! A pending report is elide's [`Report`], amended by review, beside what
//! anonymize needs that elide does not model: the [file] it was read from, and
//! the request it [replays]. It holds references and decisions, none of the
//! document's content: the enrichment a re-analysis reuses (an OCR layout, a
//! transcript) travels beside it in [`AnalyzedDocument`].
//!
//! It is the issuer's, never the certificate recipient's: its [`Source`] holds
//! the original's plain digest and the salt that seals the certificate's, and
//! either lets whoever holds the redacted file test a guess at a withheld
//! value. Keep it as private as the original, and out of logs and exports that
//! leave the issuer.
//!
//! A host persists it however it likes: serialize it, keep its [`digest`] where
//! the pending report's carrier cannot change it, and read it back against that
//! digest with [`Schema::read`], as it would a report.
//!
//! A pending report is [`Serialize`] but not `Deserialize`: reading one back
//! goes through [`Schema::read`], which checks it against the digest it had
//! when written and reads its report's modalities under the host's registry.
//! [`Schema::json_schema`] describes it under that registry, its own
//! `JsonSchema` under [`Schema::builtin`].
//!
//! [`Engine::analyze`]: crate::Engine::analyze
//! [`Engine::anonymize`]: crate::Engine::anonymize
//! [`Schema::read`]: elide::schema::Schema::read
//! [`Schema::json_schema`]: elide::schema::Schema::json_schema
//! [`Schema::builtin`]: elide::schema::Schema::builtin
//! [file]: Source
//! [replays]: Replay
//! [`AnalyzedDocument`]: crate::AnalyzedDocument
//! [`digest`]: PendingReport::digest

mod hidden;
mod replay;
mod source;
mod stored;
mod unhandled;

use elide::audit::AuditDigest;
use elide::report::Report;
use schemars::JsonSchema;
use serde::Serialize;

pub use self::replay::Replay;
pub use self::source::Source;
pub use self::unhandled::Unhandled;

/// What analyze found in one document, and every review decision since.
///
/// It holds no decisions until a review is applied.
#[derive(Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PendingReport {
    /// The detections, each with its trail.
    ///
    /// Read it through [`Report::parts`], and change it only through a review:
    /// [`EditSet::apply`] records each decision on the entities it touches.
    ///
    /// [`EditSet::apply`]: crate::review::EditSet::apply
    #[schemars(schema_with = "stored::builtin_report")]
    #[schemars(description = "The detections, each with its trail. Change it only \
        through a review, which records each decision on the entities it touches.")]
    pub report: Report,
    /// The file the detections were read from.
    pub source: Source,
    /// What anonymize runs under again.
    pub replay: Replay,
}

impl PendingReport {
    /// A digest of all of it, covering everything anonymize acts on.
    ///
    /// It spans the report with every entity's trail, the source, and what it
    /// replays, since anonymize acts on each.
    ///
    /// What [`Schema::read`] checks a stored one against. Keep it where the
    /// carrier cannot change it: on the side that wrote it, in a write-once
    /// store, or signed with a key the deployment holds. It changes with the
    /// report, so take it again after a review.
    ///
    /// [`Schema::read`]: elide::schema::Schema::read
    #[must_use]
    pub fn digest(&self) -> AuditDigest {
        elide::schema::digest(self)
    }
}

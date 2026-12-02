//! Reading an [`Audit`] back from its serialized form.
//!
//! A serialized report tags each entity group with its modality
//! *name*, so rebuilding one takes a name-to-type registry: elide's
//! [`Schema::builtin`], every modality it compiles in, which is
//! also the registry its `Report` schema describes. The rest of an
//! audit is plain data.
//!
//! [`Artifacts`](elide::report::Artifacts) persisted beside an audit
//! read back through the same registry directly:
//! `Schema::builtin().read(&expected, deserializer)`.

use elide::audit::AuditHash;
use elide::report::Report;
use elide::schema::Schema;
use elide::{Error, ErrorKind, Result};
use elide_runtime_governance::recognition::Recognition;
use elide_runtime_provider::{CodecParams, ComponentSelection, DocumentContext};
use serde::Deserialize;

use super::Audit;
use crate::file::Sha256;

impl Audit {
    /// Read an audit back from its serialized form, and check it
    /// against `expected`, the [digest](Self::digest) it had when it
    /// was written.
    ///
    /// The counterpart to serializing one: a host persists an audit
    /// between analyze and anonymize, or ships it to a reviewer and
    /// takes it back, and this is how it returns. The digest is what
    /// says it returned as it left: kept where the carrier cannot
    /// change it, it catches an entity dropped or rewritten, a trail
    /// cut back, or the request's settings swapped.
    ///
    /// # Errors
    ///
    /// Returns [`MalformedInput`](ErrorKind::MalformedInput) if the
    /// payload is not a well-formed audit, if its report names a
    /// modality elide does not compile in — rebuilding it would
    /// silently drop those entities along with any reviewer
    /// decisions on them — or if an entity's trail does not verify;
    /// [`Integrity`](ErrorKind::Integrity) if its digest is not
    /// `expected`.
    pub fn restore<'de, D>(expected: &AuditHash, deserializer: D) -> Result<Self>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = AuditWire::deserialize(deserializer)
            .map_err(|err| Error::new(ErrorKind::MalformedInput, err.to_string()))?;

        // The report is the one part that needs the registry. Its
        // own digest is not checked here: the audit's covers it,
        // with the rest of the audit beside it.
        let report: Report = Schema::builtin().read_unchecked(wire.report)?;

        let audit = Self {
            report,
            source: wire.source,
            context: wire.context,
            recognition: wire.recognition,
            codec: wire.codec,
            selection: wire.selection,
        };
        if audit.digest() != *expected {
            return Err(Error::new(
                ErrorKind::Integrity,
                "the audit does not match its digest: it was changed after it was written",
            ));
        }
        Ok(audit)
    }
}

/// The wire shape of an [`Audit`], with the report left as raw
/// values.
///
/// Mirrors `Audit`'s field names so one serialized form reads back
/// through both. The report cannot be deserialized here — it needs
/// a modality registry — so it is buffered and handed to a
/// [`Schema`] afterwards.
#[derive(Deserialize)]
struct AuditWire {
    report: serde_value::Value,
    // No `default`, as for `codec`: an audit without it cannot say
    // which file its entities sit in.
    source: Sha256,
    context: DocumentContext,
    // No `default`: unlike `selection`/`recognition` below, this is
    // always serialized, so a payload omitting it is malformed
    // rather than empty. Defaulting it to `RasterMode::Auto` would
    // let a document re-decode differently than analyze decoded it,
    // and the entity offsets recorded against the first decode
    // would land on different content.
    codec: CodecParams,
    // Defaulted: most requests run every recognizer they have, so
    // an audit omitting this is the common case rather than a
    // malformed one.
    #[serde(default)]
    selection: ComponentSelection,
    // Defaulted: most requests introduce no vocabulary of their
    // own, so an audit omitting it is the common case rather than
    // a malformed one.
    #[serde(default)]
    recognition: Vec<Recognition>,
}

//! A [`PendingReport`] as an elide [`Stored`] value: read back through the same
//! [`Schema::read`] as a report, a review, or artifacts, under the registry the
//! host reads them with.

use elide::audit::AuditHasher;
use elide::report::Report;
use elide::schema::{Schema, SchemaPending, Stored, StoredSchema, digest};
use elide::{Error, Result};
use schemars::{JsonSchema, Schema as Json, SchemaGenerator};
use serde::{Deserialize, Deserializer};

use super::{PendingReport, Replay, Source};

impl Stored for PendingReport {
    const NAME: &'static str = "elide-runtime/pending-report";

    /// The report's own digest, then the source's digest and salt, then what it
    /// replays as JSON: anonymize acts on each.
    fn digest_fields(&self, hasher: &mut AuditHasher) {
        let replay =
            serde_json::to_vec(&self.replay).expect("a pending report's replay serializes as JSON");
        hasher
            .write(&digest(&self.report))
            .bytes(self.source.sha256.as_bytes())
            .bytes(self.source.salt.as_bytes())
            .bytes(&replay);
    }

    /// Fails as [`MalformedInput`] on a payload that is not a well-formed
    /// pending report, on a report naming a modality `registry` does not read
    /// (rebuilding it would drop those entities and any decisions on them), or
    /// on an entity whose trail does not verify.
    ///
    /// [`MalformedInput`]: elide::ErrorKind::MalformedInput
    fn parse<'de, D: Deserializer<'de>>(registry: &Schema, de: D) -> Result<Self> {
        let wire =
            PendingReportWire::deserialize(de).map_err(|err| Error::malformed(err.to_string()))?;
        Ok(Self {
            // Its own digest is not checked: the pending report's covers it.
            report: wire.report.read(registry)?,
            source: wire.source,
            replay: wire.replay,
        })
    }
}

impl StoredSchema for PendingReport {
    /// The derived schema, its report's parts one arm per modality `registry`
    /// reads.
    fn schema(registry: &Schema, generator: &mut SchemaGenerator) -> Json {
        let mut schema = <Self as JsonSchema>::json_schema(generator);
        let mut report = registry.json_schema::<Report>(generator);
        let properties = schema
            .get_mut("properties")
            .and_then(|properties| properties.as_object_mut())
            .expect("a struct's schema lists its properties");
        // The derived property carries the field's description; keep it.
        if let Some(description) = properties
            .get("report")
            .and_then(|derived| derived.get("description"))
        {
            report.insert("description".to_owned(), description.clone());
        }
        properties.insert("report".to_owned(), report.into());
        schema
    }
}

/// The schema of a [`PendingReport`]'s report under every modality elide
/// compiles in, inline rather than a shared definition: a registry's own
/// replaces it ([`StoredSchema::schema`]).
pub(super) fn builtin_report(generator: &mut SchemaGenerator) -> Json {
    Schema::builtin().json_schema::<Report>(generator)
}

/// The wire form of a [`PendingReport`], its report held until the registry is
/// at hand.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingReportWire {
    report: SchemaPending<Report>,
    source: Source,
    replay: Replay,
}

//! An [`Audit`] as an elide [`Stored`] value: read back through the
//! same [`Schema::read`] as a report, a review, or artifacts, under
//! the registry the host reads them with.

use elide::report::Report;
use elide::schema::{Schema, SchemaPending, Stored, StoredSchema, digest};
use elide::{Error, Result};
use elide_runtime_governance::recognition::Recognition;
use elide_runtime_provider::{CodecParams, DocumentContext};
use schemars::{JsonSchema, Schema as Json, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize};

use super::Audit;
use crate::file::Sha256;

impl Stored for Audit {
    const NAME: &'static str = "elide-runtime/audit";

    /// The report's own digest, then the source digest, the
    /// context, the vocabularies and the decode settings, each as
    /// JSON: anonymize acts on every one of them.
    fn digest_fields(&self) -> Vec<Vec<u8>> {
        vec![
            digest(&self.report).as_bytes().to_vec(),
            self.source.as_bytes().to_vec(),
            json(&self.context),
            json(&self.recognition),
            json(&self.codec),
        ]
    }

    /// Fails as [`MalformedInput`](elide::ErrorKind::MalformedInput)
    /// on a payload that is not a well-formed audit, on a report
    /// naming a modality `registry` does not read (rebuilding it
    /// would silently drop those entities, and any reviewer
    /// decisions on them), or on an entity whose trail does not
    /// verify.
    fn parse<'de, D: Deserializer<'de>>(registry: &Schema, de: D) -> Result<Self> {
        let wire = AuditWire::deserialize(de).map_err(|err| Error::malformed(err.to_string()))?;
        Ok(Self {
            // Its own digest is not checked: the audit's covers it.
            report: wire.report.read(registry)?,
            source: wire.source,
            context: wire.context,
            recognition: wire.recognition,
            codec: wire.codec,
        })
    }
}

impl StoredSchema for Audit {
    /// The wire form, its report's parts one arm per modality
    /// `registry` reads.
    fn schema(registry: &Schema, generator: &mut SchemaGenerator) -> Json {
        json_schema!({
            "type": "object",
            "properties": {
                "report": registry.json_schema::<Report>(generator),
                "source": generator.subschema_for::<Sha256>(),
                "context": generator.subschema_for::<DocumentContext>(),
                "recognition": generator.subschema_for::<Vec<Recognition>>(),
                "codec": generator.subschema_for::<CodecParams>(),
            },
            "required": ["report", "source", "context", "codec"],
            "additionalProperties": false,
        })
    }
}

/// The wire form under every modality elide compiles in, as for
/// elide's own [`Report`]. A host registering its own reads it with
/// [`Schema::json_schema`].
impl JsonSchema for Audit {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Audit".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        concat!(module_path!(), "::Audit").into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Json {
        Schema::builtin().json_schema::<Self>(generator)
    }
}

/// The wire form of an [`Audit`], its report held until the registry
/// is at hand.
///
/// Mirrors `Audit`'s field names, so what one serializes this reads.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuditWire {
    report: SchemaPending<Report>,
    // No `default`, as for `codec`: an audit without it cannot say
    // which file its entities sit in.
    source: Sha256,
    context: DocumentContext,
    // No `default`: unlike `recognition` below, this is always
    // serialized, so a payload omitting it is malformed rather than
    // empty. Defaulting it to `RasterMode::Auto` would let a
    // document re-decode differently than analyze decoded it, and
    // the entity offsets recorded against the first decode would
    // land on different content.
    codec: CodecParams,
    // Defaulted: most requests introduce no vocabulary of their
    // own, so an audit omitting it is the common case rather than a
    // malformed one.
    #[serde(default)]
    recognition: Vec<Recognition>,
}

/// `value` as JSON, for a digest.
///
/// Infallible for the request types an audit carries, and
/// deterministic: plain data, fields in declaration order, and no
/// map that iterates in an order of its own.
fn json<T: Serialize>(value: &T) -> Vec<u8> {
    serde_json::to_vec(value).expect("an audit's request data serializes as JSON")
}

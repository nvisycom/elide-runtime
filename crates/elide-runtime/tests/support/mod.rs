//! Helpers shared by the runtime's integration tests.
//!
//! Each test binary includes this module and uses a different part
//! of it, so an item one binary leaves unused is expected.
#![allow(dead_code, unused_imports, unused_macros)]

use std::io::{Cursor, Read};
use std::path::PathBuf;

use bytes::Bytes;
use elide::entity::{Entity, LabelRef};
use elide::modality::Modality;
use elide::modality::text::Text;
use elide::report::{AppliedReport, Part, Parts, Report};
use elide::{Error, Result};
use elide_runtime::file::Document;
use elide_runtime::provider::{Deployment, Provider, RequestContext};
use elide_runtime::review::{Edit, EditSet, Suppress};
use elide_runtime::{AnonymizeRequest, Anonymized, Audit, Engine};
pub use elide_runtime_core::testing::assert_error;
pub use elide_runtime_core::{assert_err, expect_err};
use elide_runtime_governance::policy::{LabelScope, Policy, PolicyRule, Predicate, RuleDispatch};
use elide_runtime_governance::redaction::{ModalityRedactions, TextRedaction};
use uuid::Uuid;

/// Who runs a redaction, as its certificate names them.
pub const REDACTOR: &str = "redactor@example.com";

/// Who reviews a report's detections.
pub const REVIEWER: &str = "reviewer@example.com";

/// The plain-text sample most tests detect in.
pub const SAMPLE_TXT: &[u8] = include_bytes!("../testdata/sample.txt");

/// The name the sample is analyzed and anonymized under.
pub const SAMPLE_NAME: &str = "sample.txt";

/// An engine over the default deployment: the built-in recognizers,
/// no hosted backends.
pub fn engine() -> Engine {
    Engine::new(Provider::new(Deployment::default()))
}

/// A document named `name` holding `bytes`.
pub fn doc(name: &str, bytes: &'static [u8]) -> Document {
    Document::new(name.to_owned(), Bytes::from_static(bytes))
}

/// The plain-text sample.
pub fn sample() -> Document {
    doc(SAMPLE_NAME, SAMPLE_TXT)
}

/// A policy named `name` detecting `labels` under one scope named
/// `scope`, with no rules and no fallback.
pub fn scoped(name: &str, scope: &str, labels: &[&str]) -> Policy {
    Policy {
        id: Uuid::now_v7(),
        name: name.to_owned().into(),
        scopes: vec![LabelScope::new(
            scope.to_owned(),
            labels.iter().map(|label| LabelRef::new(*label)),
        )],
        ..Policy::default()
    }
}

/// Remove text entities outright, leaving every other modality to
/// the next rule.
pub fn remove() -> ModalityRedactions {
    ModalityRedactions::text(TextRedaction::Remove)
}

/// `policy`, with a fallback removing whatever no rule claims.
pub fn removing(policy: Policy) -> Policy {
    Policy {
        fallback: Some(remove()),
        ..policy
    }
}

/// A rule named `name` running `action` where `predicate` holds.
pub fn rule(name: &str, predicate: Predicate, action: ModalityRedactions) -> PolicyRule {
    PolicyRule {
        id: Uuid::now_v7(),
        name: name.to_owned().into(),
        description: None,
        attribution: None,
        dispatch: RuleDispatch::Predicated {
            predicate,
            action: Box::new(action),
        },
    }
}

/// Analyze `document` under `policies`, asserting nothing about it.
pub async fn analyze(engine: &Engine, document: Document, policies: &[Policy]) -> Audit {
    analyze_with(engine, document, policies, &RequestContext::new()).await
}

/// Analyze `document` under `policies` with `request`.
pub async fn analyze_with(
    engine: &Engine,
    document: Document,
    policies: &[Policy],
    request: &RequestContext,
) -> Audit {
    engine
        .analyze(document, policies, request)
        .await
        .expect("analyze succeeds")
        .audit
}

/// Anonymize `document` from `audit` under `policies`, run by `by`.
pub async fn anonymize(
    engine: &Engine,
    document: Document,
    audit: Audit,
    policies: &[Policy],
    by: &str,
) -> Anonymized {
    engine
        .anonymize(document, audit, &AnonymizeRequest::new(policies, by))
        .await
        .expect("anonymize succeeds")
}

/// Analyze `document` under `policies`, then anonymize it, run by
/// `by`.
pub async fn redact(
    engine: &Engine,
    document: Document,
    policies: &[Policy],
    by: &str,
) -> Anonymized {
    let audit = analyze(engine, document.clone(), policies).await;
    anonymize(engine, document, audit, policies, by).await
}

/// The redacted file, as text.
pub fn body(anonymized: &Anonymized) -> String {
    String::from_utf8(anonymized.document.bytes.to_vec()).expect("the redacted file is UTF-8")
}

/// `audit` written as JSON and read back against its digest, as a
/// host stores and restores it between the passes.
pub fn round_trip(audit: &Audit) -> Audit {
    let json = serde_json::to_string(audit).expect("an audit serializes");
    let mut de = serde_json::Deserializer::from_str(&json);
    Audit::restore(&audit.digest(), &mut de).expect("an audit reads back")
}

/// Suppress the text entity `id`, applied as [`REVIEWER`].
pub fn suppress(audit: &mut Audit, id: Uuid, reason: Option<&str>) {
    let mut edits = EditSet::default();
    edits.edit(Edit::<Text>::Suppress(Suppress {
        id,
        reason: reason.map(Into::into),
    }));
    edits
        .apply(&mut audit.report, REVIEWER)
        .expect("the edit names an entity the report holds");
}

/// The entry `name` of the zip archive `archive`.
pub fn zip_entry(archive: &[u8], name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).expect("a zip archive");
    let mut entry = zip
        .by_name(name)
        .unwrap_or_else(|err| panic!("the archive holds `{name}`: {err}"));
    let mut out = Vec::new();
    entry.read_to_end(&mut out).expect("the entry reads");
    out
}

/// Write `bytes` to `tests/testdata/{stem}.{tag}` so a human can open
/// the artefact after a run. Gitignored.
///
/// `tag` is everything after the stem's dot: `"out.docx"` for a
/// redacted document, `"audit.json"` for a JSON audit,
/// `"audit-entities.csv"` for a CSV table.
pub fn write_artefact(stem: &str, tag: &str, bytes: &[u8]) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/testdata")
        .join(format!("{stem}.{tag}"));
    std::fs::write(&path, bytes)
        .unwrap_or_else(|err| panic!("write artefact {}: {err}", path.display()));
}

/// Reading the one document a single-document report holds.
pub trait SoleDocument {
    /// The top-level document, as modality `M`.
    ///
    /// # Errors
    ///
    /// When the report holds no top-level document, or more than
    /// one, or holds it as another modality.
    fn document<M: Modality>(&self) -> Result<Part<'_, M>>;

    /// The text entities of the top-level document, which must be a
    /// text body.
    fn text_entities(&self) -> &[Entity<Text>] {
        self.document::<Text>()
            .expect("the report's sole document is a text body")
            .entities()
    }
}

impl SoleDocument for Report {
    fn document<M: Modality>(&self) -> Result<Part<'_, M>> {
        sole(self.parts())
    }
}

impl SoleDocument for AppliedReport {
    fn document<M: Modality>(&self) -> Result<Part<'_, M>> {
        sole(self.parts())
    }
}

/// The top-level document `parts` reads, as modality `M`.
fn sole<M: Modality>(parts: Parts<'_>) -> Result<Part<'_, M>> {
    let mut documents = parts.ids().filter(|(id, _)| id.depth() == 1);
    let (Some((id, _)), None) = (documents.next(), documents.next()) else {
        return Err(Error::malformed("the report holds no sole document"));
    };
    parts.get::<M>(id)
}

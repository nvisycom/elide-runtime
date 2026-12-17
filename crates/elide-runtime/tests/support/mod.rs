//! Helpers shared by the runtime's integration tests.
//!
//! Each test binary includes this module and uses a different part of it, so an
//! item one binary leaves unused is expected.
#![allow(dead_code, unused_imports, unused_macros)]

use std::io::{Cursor, Read};
use std::path::PathBuf;

use bytes::Bytes;
use elide::entity::{Entity, LabelRef};
use elide::modality::Modality;
use elide::modality::text::Text;
use elide::report::{AppliedReport, Part, Parts, Report};
use elide::schema::Schema;
use elide::{Error, PartId, Result};
use elide_runtime::file::Document;
use elide_runtime::provider::deployment::Deployment;
use elide_runtime::provider::{Provider, RequestContext};
use elide_runtime::review::{Edit, EditSet, Suppress};
use elide_runtime::{AnonymizeRequest, AnonymizedDocument, Engine, PendingReport};
pub use elide_runtime_core::testing::assert_error;
pub use elide_runtime_core::{assert_err, expect_err};
use elide_runtime_governance::policy::{LabelScope, Policy, PolicyRule, Predicate, RuleDispatch};
use elide_runtime_governance::redaction::{Fallback, ModalityRedactions, TextRedaction};
use uuid::Uuid;

/// Who runs a redaction, as its certificate names them.
pub const REDACTOR: &str = "redactor@example.com";

/// Who reviews a report's detections.
pub const REVIEWER: &str = "reviewer@example.com";

/// The plain-text sample most tests detect in.
pub const SAMPLE_TXT: &[u8] = include_bytes!("../testdata/sample.txt");

/// The name the sample is analyzed and anonymized under.
pub const SAMPLE_NAME: &str = "sample.txt";

/// An engine over the default deployment: the built-in recognizers, no hosted
/// backends.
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

/// A policy named `name` detecting `labels` under one scope named `scope`, with
/// no rules and a fallback keeping whatever it detects.
pub fn scoped(name: &str, scope: &str, labels: &[&str]) -> Policy {
    Policy::new(Uuid::now_v7(), name.to_owned(), Fallback::keep()).with_scopes(vec![
        LabelScope::new(
            scope.to_owned(),
            labels.iter().map(|label| LabelRef::new(*label)),
        ),
    ])
}

/// Remove text entities outright, leaving every other modality to the next
/// rule.
pub fn remove() -> ModalityRedactions {
    ModalityRedactions::text(TextRedaction::Remove)
}

/// `policy`, with a fallback removing whatever no rule claims.
pub fn removing(policy: Policy) -> Policy {
    Policy {
        fallback: Fallback::default(),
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
pub async fn analyze(engine: &Engine, document: Document, policies: &[Policy]) -> PendingReport {
    analyze_with(engine, document, policies, &RequestContext::new()).await
}

/// Analyze `document` under `policies` with `request`.
pub async fn analyze_with(
    engine: &Engine,
    document: Document,
    policies: &[Policy],
    request: &RequestContext,
) -> PendingReport {
    engine
        .analyze(document, policies, request)
        .await
        .expect("analyze succeeds")
        .pending
}

/// Anonymize `document` from `pending` under `policies`, run by `by`.
pub async fn anonymize(
    engine: &Engine,
    document: Document,
    pending: PendingReport,
    policies: &[Policy],
    by: &str,
) -> AnonymizedDocument {
    engine
        .anonymize(document, pending, &AnonymizeRequest::new(policies, by))
        .await
        .expect("anonymize succeeds")
}

/// Analyze `document` under `policies`, then anonymize it, run by `by`.
pub async fn redact(
    engine: &Engine,
    document: Document,
    policies: &[Policy],
    by: &str,
) -> AnonymizedDocument {
    let pending = analyze(engine, document.clone(), policies).await;
    anonymize(engine, document, pending, policies, by).await
}

/// The redacted file, as text.
pub fn body(anonymized: &AnonymizedDocument) -> String {
    String::from_utf8(anonymized.document.bytes.to_vec()).expect("the redacted file is UTF-8")
}

/// `pending` written as JSON and read back against its digest, as a host stores
/// and restores it between the passes.
pub fn round_trip(pending: &PendingReport) -> PendingReport {
    let json = serde_json::to_string(pending).expect("a pending report serializes");
    let mut de = serde_json::Deserializer::from_str(&json);
    Schema::builtin()
        .read::<PendingReport, _>(&pending.digest(), &mut de)
        .expect("a pending report reads back")
}

/// Suppress the text entity `id`, applied as [`REVIEWER`].
pub fn suppress(pending: &mut PendingReport, id: Uuid, reason: Option<&str>) {
    let mut edits = EditSet::default();
    edits.edit(Edit::<Text>::Suppress(Suppress {
        id,
        reason: reason.map(Into::into),
    }));
    edits
        .apply(&mut pending.report, REVIEWER)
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

/// Write `bytes` to `tests/testdata/{stem}.{tag}` so a human can open the
/// artefact after a run. Gitignored.
///
/// `tag` is everything after the stem's dot: `"out.docx"` for a redacted
/// document, `"pending.json"` for a JSON pending report,
/// `"pending-entities.csv"` for a CSV table.
pub fn write_artefact(stem: &str, tag: &str, bytes: &[u8]) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/testdata")
        .join(format!("{stem}.{tag}"));
    std::fs::write(&path, bytes)
        .unwrap_or_else(|err| panic!("write artefact {}: {err}", path.display()));
}

/// Reading the document's own content, the root part, from a report.
pub trait RootPart {
    /// The report's parts.
    fn report_parts(&self) -> Parts<'_>;

    /// The root part, as modality `M`.
    ///
    /// # Errors
    ///
    /// When the report holds no root part, or holds it as another modality.
    fn root<M: Modality>(&self) -> Result<Part<'_, M>> {
        self.report_parts().get::<M>(&PartId::root())
    }

    /// The text entities of the root part, which must be a text body.
    fn text_entities(&self) -> &[Entity<Text>] {
        self.root::<Text>()
            .expect("the document's own content is a text body")
            .entities()
    }
}

impl RootPart for Report {
    fn report_parts(&self) -> Parts<'_> {
        self.parts()
    }
}

impl RootPart for AppliedReport {
    fn report_parts(&self) -> Parts<'_> {
        self.parts()
    }
}

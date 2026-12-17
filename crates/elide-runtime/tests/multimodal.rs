//! End-to-end at the engine layer over a DOCX (text body + embedded PNG):
//! analyze, override one entity, anonymize, assert the body changed and the
//! image part round-tripped unchanged.

mod support;

use elide::audit::AuditHash;
use elide::modality::image::Image;
use elide::report::Report;
use elide::schema::Schema;
use elide::{ErrorKind, PartId};
use elide_runtime::file::Document;
use elide_runtime::provider::deployment::Deployment;
use elide_runtime::provider::deployment::component::OcrBackend;
use elide_runtime::provider::{Provider, RequestContext};
use elide_runtime::{AnonymizeRequest, Engine, PendingReport, Replay, Source};
use elide_runtime_governance::policy::{Policy, Predicate};
use elide_runtime_governance::redaction::Fallback;
use support::{
    REDACTOR, RootPart, analyze, analyze_with, anonymize, assert_err, doc, expect_err, remove,
    removing, rule, scoped, zip_entry,
};

use self::support::write_artefact;

const SAMPLE_DOCX: &[u8] = include_bytes!("testdata/sample.docx");
const IMAGE_PART_ID: &str = "word/media/image1.png";
/// The name the fixture is analyzed under: since elide unified the body into
/// the part tree, it roots every part path in the report.
const DOCUMENT: &str = "sample.docx";

fn raw_docx() -> Document {
    doc(DOCUMENT, SAMPLE_DOCX)
}

fn engine() -> Engine {
    let deployment = Deployment::builder()
        .ocr("mock", OcrBackend::Mock)
        .finish()
        .build()
        .expect("one mock enricher is a valid lineup");
    Engine::new(Provider::new(deployment))
}

/// Detect the fixture's contact labels without redacting them. A request names
/// the labels to find; these tests assert on what detection produced and on
/// part round-tripping.
fn detect_only() -> Policy {
    scoped(
        "detect-contacts",
        "contact",
        &["email_address", "phone_number"],
    )
}

#[tokio::test]
async fn analyze_captures_text_body_and_image_part() {
    let analyzed = analyze(&engine(), raw_docx(), &[detect_only()]).await;

    let text_entities = analyzed.report.text_entities();
    assert!(
        !text_entities.is_empty(),
        "fixture should carry at least one body entity",
    );

    let part_id = PartId::leaf(IMAGE_PART_ID);
    assert!(
        analyzed.report.parts().get::<Image>(&part_id).is_ok(),
        "expected part `{IMAGE_PART_ID}` to carry Image entities; got parts: {:?}",
        analyzed
            .report
            .parts()
            .ids()
            .map(|(id, _)| id.to_string())
            .collect::<Vec<_>>(),
    );
}

#[tokio::test]
async fn anonymize_redacts_targeted_entity_and_preserves_other_parts() {
    let engine = engine();
    let analyzed = analyze(&engine, raw_docx(), &[detect_only()]).await;
    let entities = analyzed.report.text_entities();
    assert!(
        !entities.is_empty(),
        "fixture should carry at least one entity"
    );
    // A policy that erases everything it sees, so the body is
    // guaranteed to change while the image part is left alone.
    let review_policy = removing(scoped("erase-everything", "contact", &["email_address"]));

    let outcome = anonymize(&engine, raw_docx(), analyzed, &[review_policy], REDACTOR).await;
    write_artefact("sample", "out.docx", &outcome.document.bytes);

    let original_body = zip_entry(SAMPLE_DOCX, "word/document.xml");
    let redacted_body = zip_entry(&outcome.document.bytes, "word/document.xml");
    assert_ne!(
        redacted_body, original_body,
        "the policy's erase must change the body XML",
    );

    let image_bytes = zip_entry(&outcome.document.bytes, IMAGE_PART_ID);
    let original_image = zip_entry(SAMPLE_DOCX, IMAGE_PART_ID);
    assert_eq!(
        image_bytes, original_image,
        "image part must round-trip unchanged when no override targets it",
    );
}

#[tokio::test]
async fn pending_report_context_mirrors_spec_scope_and_carries_correlation_id() {
    let mut spec = RequestContext::new();
    spec.context.metadata.tags = vec!["gdpr-request".into()];
    spec.context.metadata.purpose = Some("dsar-response".into());
    spec.context.metadata.audience = vec!["data-subject".into(), "compliance-review".into()];

    let pending = analyze_with(&engine(), raw_docx(), &[detect_only()], &spec).await;

    assert_eq!(
        pending.replay.context.metadata.tags, spec.context.metadata.tags,
        "the pending report must carry back the caller-asserted scope tags",
    );
    assert_eq!(
        pending.replay.context.metadata.purpose, spec.context.metadata.purpose,
        "the pending report must carry back the caller-asserted scope purpose",
    );
    assert_eq!(
        pending.replay.context.metadata.audience, spec.context.metadata.audience,
        "the pending report must carry back the caller-asserted scope audience",
    );
}

#[tokio::test]
async fn anonymize_succeeds_when_policies_supply_catalog_afresh() {
    let engine = engine();

    let policy = detect_only();
    let analyzed = analyze(&engine, raw_docx(), std::slice::from_ref(&policy)).await;

    engine
        .anonymize(
            raw_docx(),
            analyzed,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
        )
        .await
        .expect("anonymize succeeds when catalog is re-derived from the same policy set");
}

#[tokio::test]
async fn pending_report_rejects_a_missing_round_trip_field_on_deserialize() {
    let analyzed = analyze(&engine(), raw_docx(), &[detect_only()]).await;
    let serialized = serde_json::to_value(&analyzed).expect("serialize");

    // Each is always serialized, and each pins something anonymize
    // must not re-derive: which file the entities sit in, the salt
    // its certificate is sealed with, what the caller asserted, and
    // how the document decodes. A payload missing one is malformed,
    // not empty: defaulting `codec` would re-decode a PDF
    // differently than analyze did, landing entity offsets on
    // different content.
    for (group, field) in [
        ("source", "sha256"),
        ("source", "salt"),
        ("replay", "context"),
        ("replay", "codec"),
    ] {
        let mut value = serialized.clone();
        value[group]
            .as_object_mut()
            .expect("object")
            .remove(field)
            .unwrap_or_else(|| panic!("`{group}.{field}` was serialized"));

        let json = serde_json::to_string(&value).expect("re-serialize");
        let mut de = serde_json::Deserializer::from_str(&json);
        let err = expect_err!(
            Schema::builtin().read::<PendingReport, _>(&analyzed.digest(), &mut de),
            "deserializing without `{group}.{field}` must fail"
        );
        assert!(
            err.to_string().contains(field),
            "missing-field error must name `{field}`, got: {err}",
        );
    }
}

#[tokio::test]
async fn analyze_rejects_policy_that_references_unknown_group() {
    let engine = engine();
    let rule = rule(
        "sweep",
        Predicate::LabelInScope {
            scope: "definitely_no_such_group".to_owned(),
        },
        remove(),
    );
    let policy = Policy::new(uuid::Uuid::now_v7(), "unknown-group", Fallback::default())
        .with_rules(vec![rule]);

    let err = expect_err!(
        engine
            .analyze(
                raw_docx(),
                std::slice::from_ref(&policy),
                &RequestContext::new(),
            )
            .await,
        "analyze must reject unknown group references"
    );
    assert!(
        err.to_string().contains("definitely_no_such_group"),
        "error must name the unknown group, got: {err}",
    );
}

#[tokio::test]
async fn anonymize_rejects_a_pending_report_that_never_ran_analyze() {
    // A pending report with no body was never analyzed. Applying it would
    // hand back the document unredacted and report success, which a
    // caller cannot tell from "there was nothing to redact" — so it
    // is refused instead.
    let engine = engine();
    let pending = PendingReport {
        report: Report::new([SAMPLE_DOCX].digest()),
        source: Source::of(SAMPLE_DOCX).expect("a source"),
        replay: Replay::default(),
    };

    assert_err!(
        engine
            .anonymize(
                raw_docx(),
                pending,
                &AnonymizeRequest::new(&[detect_only()], REDACTOR),
            )
            .await,
        ErrorKind::Configuration,
        "analyze must run first",
        "a pending report with no body must not silently redact nothing"
    );
}

/// Artifacts ride beside the pending report, not on it: an image body's OCR
/// enrichment reaches the caller through [`AnalyzedDocument::artifacts`],
/// survives a JSON round trip through `Schema::read`, and seeds `re_analyze` —
/// while the serialized pending report itself carries no document content.
#[tokio::test]
async fn artifacts_round_trip_beside_the_pending_report_and_seed_a_re_run() {
    let engine = engine();
    let analyzed = engine
        .analyze(raw_docx(), &[detect_only()], &RequestContext::new())
        .await
        .expect("analyze succeeds");

    // The pending report serializes without the enrichment: it holds
    // references and decisions, so persisting one cannot leak the
    // document's content.
    let pending_json =
        serde_json::to_string(&analyzed.pending).expect("the pending report serializes");
    assert!(
        !pending_json.contains("artifacts"),
        "the pending report must not carry enrichment content",
    );

    // The artifacts serialize separately and rebuild through the engine.
    let json = serde_json::to_string(&analyzed.artifacts).expect("artifacts serialize");
    let mut de = serde_json::Deserializer::from_str(&json);
    let restored = Schema::builtin()
        .read(&analyzed.artifacts.digest(), &mut de)
        .expect("artifacts rebuild from the wire");

    // The restored set seeds a re-run, which detects as the first pass did.
    let again = engine
        .re_analyze(
            raw_docx(),
            &[detect_only()],
            &RequestContext::new(),
            &restored,
        )
        .await
        .expect("re_analyze succeeds");

    let first = analyzed.pending.report.text_entities().len();
    let second = again.pending.report.text_entities().len();
    assert_eq!(
        first, second,
        "a seeded re-run finds what the first pass found",
    );
}

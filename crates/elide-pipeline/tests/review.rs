//! The three things a reviewer can do to a detection, end to end
//! through a stateless JSON round-trip.
//!
//! Each action has one home, and this asserts each reaches apply:
//! `suppress` leaves an entity alone, `include` redacts one
//! recognition missed, and `review` swaps the operator the policy
//! would have used. The round-trip is the point: a host persists
//! the audit and posts it back, so a decision that does not
//! survive serialization is a decision silently dropped.

mod support;

use bytes::Bytes;
use elide::ErrorKind;
use elide::audit::{Actor, AuditKind};
use elide::certificate::{Disclosure, Finding};
use elide::entity::{Entity, LabelRef};
use elide::modality::image::{Image, ImageLocation};
use elide::modality::text::{Text, TextLocation};
use elide::primitive::{BoundingBox, Point};
use elide::redaction::Attribution;
use elide::report::AppliedReport;
use elide_pipeline::file::{Document, Sha256};
use elide_pipeline::provider::{Deployment, Provider, RequestContext};
use elide_pipeline::review::{Add, Edit, EditError, EditSet, Retag, Suppress};
use elide_pipeline::{AnonymizeRequest, Audit, Engine};
use elide_schema::policy::{LabelScope, Policy};
use elide_schema::redaction::{ModalityRedactions, TextRedaction};
use support::SoleDocument;
use uuid::Uuid;

/// The reviewer every edit is applied as.
const REVIEWER: &str = "reviewer@example.com";

const SAMPLE: &[u8] = b"Email alice@example.com or bob@example.com. Case SECRET-9 open.";
/// The name the sample is analyzed under, which roots every part
/// path in the report.
const DOCUMENT: &str = "sample.txt";
const POLICY_ID: uuid::Uuid = uuid::Uuid::from_u128(0x0123_4567_89ab_7000_8000_0000_0000_0042);

/// Byte range of `needle` in the sample, so a hand-built entity
/// lands on a real span instead of a hardcoded offset.
fn span_of(needle: &[u8]) -> TextLocation {
    let start = SAMPLE
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("needle present in sample");
    TextLocation::inline(start..start + needle.len())
}

/// Remove every `email_address` through the policy fallback.
fn policy() -> Policy {
    Policy {
        id: POLICY_ID,
        name: "sweep".into(),
        scopes: vec![LabelScope::new(
            "contact",
            vec![LabelRef::new("email_address")],
        )],
        fallback: Some(ModalityRedactions {
            text: Some(TextRedaction::Remove),
            ..Default::default()
        }),
        ..Policy::default()
    }
}

fn doc() -> Document {
    Document::new(DOCUMENT, Bytes::from_static(SAMPLE))
}

/// Analyze, collect reviewer edits, apply them, then round-trip the
/// audit through JSON before anonymizing: the path a stateless host
/// actually takes.
async fn review_and_apply(review: impl FnOnce(&Audit, &mut EditSet)) -> (String, AppliedReport) {
    let engine = Engine::new(Provider::new(Deployment::default()));
    let policy = policy();
    let mut audit = engine
        .analyze(doc(), std::slice::from_ref(&policy), &RequestContext::new())
        .await
        .expect("analyze")
        .audit;

    // The reviewer's edits are the caller's own value; applying
    // them amends the report, and the audit carries the amended
    // detections onward.
    let mut edits = EditSet::default();
    review(&audit, &mut edits);
    edits
        .apply(&mut audit.report, REVIEWER)
        .expect("edits apply to this report");

    let posted_back = round_trip(&audit);
    let out = engine
        .anonymize(
            doc(),
            posted_back,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REVIEWER),
        )
        .await
        .expect("anonymize");
    (
        String::from_utf8_lossy(&out.document.bytes).into_owned(),
        out.report,
    )
}

/// Serialize `audit` and read it back the way a host does: against
/// the digest kept when it was written.
fn round_trip(audit: &Audit) -> Audit {
    let digest = audit.digest();
    let json = serde_json::to_string(audit).expect("audit serializes");
    let mut de = serde_json::Deserializer::from_str(&json);
    Audit::restore(&digest, &mut de).expect("audit deserializes")
}

/// Every finding the applied report's certificate discloses because
/// no rule of the policy matched it: what passed through unredacted
/// with nothing recording why.
fn unmatched(report: &AppliedReport) -> Vec<Finding> {
    report
        .certificate()
        .documents
        .into_iter()
        .flat_map(|document| document.disclosed)
        .filter(|disclosed| matches!(disclosed.why, Disclosure::Unmatched))
        .map(|disclosed| disclosed.finding)
        .collect()
}

/// Body finding ids in document order, so index 0 is the first
/// entity in the text rather than whatever order the recognizer
/// emitted. Decisions key by id, so this is what a caller indexes.
/// Detection drops stay in the report, suppressed, and are left out.
fn ordered(audit: &Audit) -> Vec<Uuid> {
    let mut entities: Vec<&Entity<Text>> = audit
        .report
        .document::<Text>()
        .ok()
        .map(|part| part.entities())
        .expect("a text body")
        .iter()
        .filter(|e| !e.is_dropped())
        .collect();
    entities.sort_by_key(|e| e.location().range().map(|r| r.start).unwrap_or(usize::MAX));
    entities.iter().map(|e| e.id()).collect()
}

/// The body entity `id`, for asserting on its trail.
fn entity<R: SoleDocument>(report: &R, id: Uuid) -> &Entity<Text> {
    report
        .document::<Text>()
        .ok()
        .map(|part| part.entities())
        .expect("a text body")
        .iter()
        .find(|e| e.id() == id)
        .expect("entity present")
}

#[tokio::test]
async fn baseline_redacts_every_detection() {
    let (out, _) = review_and_apply(|_, _| {}).await;
    assert!(!out.contains("alice@example.com"), "{out}");
    assert!(!out.contains("bob@example.com"), "{out}");
    // Not detected, so untouched without a manual include.
    assert!(out.contains("SECRET-9"), "{out}");
}

#[tokio::test]
async fn suppress_leaves_the_entity_alone() {
    let (out, report) = review_and_apply(|audit, edits| {
        let id = ordered(audit)[0];
        edits.edit(Edit::<Text>::Suppress(Suppress {
            id,
            reason: Some("known test account".to_owned()),
        }));
    })
    .await;

    assert!(
        out.contains("alice@example.com"),
        "suppressed entity must survive redaction: {out}"
    );
    assert!(
        !out.contains("bob@example.com"),
        "an unsuppressed sibling must still be redacted: {out}"
    );

    // The decision is auditable, not merely effective.
    let suppressed = report
        .document::<Text>()
        .ok()
        .map(|part| part.entities())
        .expect("a text body")
        .iter()
        .find(|e| e.is_suppressed())
        .expect("an entity reports itself suppressed after the round-trip");
    let event = suppressed
        .audit()
        .events()
        .iter()
        .find(|e| matches!(e.kind, AuditKind::Manual(_)))
        .expect("suppression records a Manual event");
    assert_eq!(
        event.actor(),
        Some(Actor::Reviewer(REVIEWER)),
        "the reviewer who applied the edits is the one the event names",
    );
    let AuditKind::Manual(manual) = &event.kind else {
        unreachable!("matched above")
    };
    let Some(Attribution::Freeform(freeform)) = &manual.attribution else {
        panic!("the rationale rides on a freeform attribution");
    };
    assert_eq!(freeform.name.as_str(), "known test account");
    assert!(
        suppressed.audit().verify().is_ok(),
        "the hash chain still verifies after a suppression round-trip"
    );
}

#[tokio::test]
async fn include_redacts_what_recognition_missed() {
    let (out, _) = review_and_apply(|_, edits| {
        edits.edit(Edit::Add(Add::<Text> {
            label: LabelRef::new("email_address"),
            location: span_of(b"SECRET-9"),
            part: None,
            reason: None,
        }));
    })
    .await;

    assert!(
        !out.contains("SECRET-9"),
        "an included entity is redacted like a detected one: {out}"
    );
}

#[tokio::test]
async fn include_stamps_manual_provenance() {
    let engine = Engine::new(Provider::new(Deployment::default()));
    let policy = policy();
    let mut audit = engine
        .analyze(doc(), std::slice::from_ref(&policy), &RequestContext::new())
        .await
        .expect("analyze")
        .audit;

    let before = ordered(&audit);
    let mut edits = EditSet::default();
    edits.edit(Edit::Add(Add::<Text> {
        label: LabelRef::new("email_address"),
        location: span_of(b"SECRET-9"),
        part: None,
        reason: None,
    }));
    edits
        .apply(&mut audit.report, REVIEWER)
        .expect("the add applies");
    let id = ordered(&audit)
        .into_iter()
        .find(|id| !before.contains(id))
        .expect("the add included an entity");

    let birth = &entity(&audit.report, id).audit().events()[0];
    assert!(
        matches!(birth.kind, AuditKind::Included(_)),
        "an included entity is born of the reviewer's decision, so it \
         is never mistaken for an automatic detection",
    );
    assert_eq!(
        birth.actor(),
        Some(Actor::Reviewer(REVIEWER)),
        "and names who made it"
    );
}

#[tokio::test]
async fn include_rejects_a_foreign_modality() {
    let engine = Engine::new(Provider::new(Deployment::default()));
    let policy = policy();
    let mut audit = engine
        .analyze(doc(), std::slice::from_ref(&policy), &RequestContext::new())
        .await
        .expect("analyze")
        .audit;

    let mut edits = EditSet::default();
    edits.edit(Edit::Add(Add::<Image> {
        label: LabelRef::new("person_name"),
        location: ImageLocation::new(BoundingBox::new(Point::new(0.0, 0.0), Point::new(4.0, 4.0))),
        part: Some(vec![DOCUMENT.to_owned()]),
        reason: None,
    }));
    assert!(
        matches!(
            edits.apply(&mut audit.report, REVIEWER),
            Err(EditError::UnknownPart { .. })
        ),
        "an image entity cannot join a text document",
    );
}

#[tokio::test]
async fn several_edits_compose_in_one_pass() {
    let (out, _) = review_and_apply(|audit, edits| {
        let ids = ordered(audit);
        edits.edit(Edit::<Text>::Suppress(Suppress {
            id: ids[0],
            reason: Some("false positive".to_owned()),
        }));
        edits.edit(Edit::Retag(Retag::<Text> {
            id: ids[1],
            label: Some(LabelRef::new("not_covered_by_policy")),
            location: None,
            reason: None,
        }));
        edits.edit(Edit::Add(Add::<Text> {
            label: LabelRef::new("email_address"),
            location: span_of(b"SECRET-9"),
            part: None,
            reason: None,
        }));
    })
    .await;

    assert!(out.contains("alice@example.com"), "suppressed: {out}");
    assert!(
        out.contains("bob@example.com"),
        "retagged out of the policy's scope, so left alone: {out}",
    );
    assert!(!out.contains("SECRET-9"), "included and redacted: {out}");
}

#[tokio::test]
async fn analyze_records_the_policy_pick_for_review() {
    // The point of the pick pass: a reviewer must be able to see
    // *what would happen and why* before overriding anything.
    let engine = Engine::new(Provider::new(Deployment::default()));
    let policy = policy();
    let audit = engine
        .analyze(doc(), std::slice::from_ref(&policy), &RequestContext::new())
        .await
        .expect("analyze")
        .audit;

    let posted_back = round_trip(&audit);

    for entity in posted_back
        .report
        .document::<Text>()
        .ok()
        .map(|part| part.entities())
        .expect("a text body")
        .iter()
        .filter(|e| !e.is_dropped())
    {
        let selection = entity
            .audit()
            .selection()
            .expect("every covered entity carries its pick after analyze");
        assert_eq!(
            selection.operator.name.as_str(),
            "remove",
            "the pick names the operator the policy fallback would run",
        );
        assert!(
            selection.attribution.is_some(),
            "the pick carries the policy's own rationale, not just an operator id",
        );
        assert!(
            entity.audit().verify().is_ok(),
            "recording a pick keeps the hash chain intact",
        );
    }
}

#[tokio::test]
async fn a_suppression_supersedes_the_pick_before_it() {
    // The pick is recorded at analyze, before any reviewer has seen
    // it, so a later suppression cannot un-record it. What matters is
    // that the suppression is the *newer* event and that no further
    // pick lands after it: the trail reads "we would have erased
    // this, then a human said leave it", which is the history, and
    // the entity is skipped.
    let engine = Engine::new(Provider::new(Deployment::default()));
    let policy = policy();
    let mut audit = engine
        .analyze(doc(), std::slice::from_ref(&policy), &RequestContext::new())
        .await
        .expect("analyze")
        .audit;

    let target = ordered(&audit)[0];
    assert!(
        entity(&audit.report, target).audit().selection().is_some(),
        "precondition: analyze recorded a pick",
    );

    let mut edits = EditSet::default();
    edits.edit(Edit::<Text>::Suppress(Suppress {
        id: target,
        reason: Some("false positive".to_owned()),
    }));
    edits
        .apply(&mut audit.report, REVIEWER)
        .expect("the edits apply to this report");
    let anonymized = engine
        .anonymize(
            doc(),
            audit,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REVIEWER),
        )
        .await
        .expect("anonymize");

    let record = entity(&anonymized.report, target);
    assert!(
        record.is_suppressed(),
        "the suppression is what holds after apply",
    );

    // No Redacted event: nothing ran on it, despite the earlier pick.
    assert!(
        record.audit().redaction().is_none(),
        "a suppressed entity is never redacted, whatever its pick said",
    );

    // And the suppression is the last word on the trail.
    let last_decision = record
        .audit()
        .events()
        .iter()
        .rev()
        .find_map(|e| match &e.kind {
            AuditKind::Manual(m) => Some(format!("manual:{:?}", m.intent)),
            AuditKind::Selected(_) => Some("selected".to_owned()),
            _ => None,
        });
    assert_eq!(
        last_decision.as_deref(),
        Some("manual:Suppress"),
        "no pick is recorded after the suppression",
    );
}

#[tokio::test]
async fn anonymize_does_not_restamp_a_reviewers_decision() {
    // `apply_suppressions` runs on every anonymize, over a report the
    // reviewer's edit already stamped: the decision is recorded once,
    // by the review, not again by the pass that honours it.
    let engine = Engine::new(Provider::new(Deployment::default()));
    let policy = policy();
    let mut audit = engine
        .analyze(doc(), std::slice::from_ref(&policy), &RequestContext::new())
        .await
        .expect("analyze")
        .audit;

    let target = ordered(&audit)[0];
    let mut edits = EditSet::default();
    edits.edit(Edit::<Text>::Suppress(Suppress {
        id: target,
        reason: None,
    }));
    edits
        .apply(&mut audit.report, REVIEWER)
        .expect("the edits apply to this report");
    let anonymized = engine
        .anonymize(
            doc(),
            audit,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REVIEWER),
        )
        .await
        .expect("anonymize");

    let manual_count = entity(&anonymized.report, target)
        .audit()
        .events()
        .iter()
        .filter(|e| matches!(e.kind, AuditKind::Manual(_)))
        .count();
    assert_eq!(
        manual_count, 1,
        "one suppression leaves one Manual event through anonymize",
    );
}

#[tokio::test]
async fn an_add_edit_redacts_what_recognition_missed() {
    // The whole point of `Edit::Add`: a reviewer names a span the
    // recognizers never flagged, and the policy set redacts it like
    // any detection. No hand-built entity, no fabricated pattern
    // event — elide mints the id and stamps the human provenance.
    let (out, report) = review_and_apply(|_, edits| {
        edits.edit(Edit::Add(Add::<Text> {
            label: LabelRef::new("email_address"),
            location: span_of(b"SECRET-9"),
            part: None,
            reason: Some("recognizer missed it".to_owned()),
        }));
    })
    .await;

    // A reviewer-added entity the policy covers is picked like any
    // other, so it carries a `Selected` event and does not read as
    // unhandled. Excluding manually-flagged entities outright would
    // hide the case that matters: an addition the policy set does
    // *not* cover, which survives into the output.
    assert!(
        unmatched(&report).is_empty(),
        "a redacted addition is not left unmatched: {:?}",
        unmatched(&report),
    );
    assert!(
        !out.contains("SECRET-9"),
        "a reviewer-added entity is redacted by the policy set: {out}",
    );

    let added = report
        .document::<Text>()
        .ok()
        .map(|part| part.entities())
        .expect("text body")
        .iter()
        .find(|e| *e.location() == span_of(b"SECRET-9"))
        .expect("the added entity is on the report");
    assert!(
        added
            .audit()
            .events()
            .iter()
            .any(|e| matches!(e.kind, AuditKind::Included(_))),
        "it is born of an inclusion, so it is never mistaken for an \
         automatic detection",
    );
}

#[tokio::test]
async fn a_retag_edit_moves_the_entity_out_of_policy_scope() {
    // Retagging into a label the policy does not cover leaves the
    // entity alone — exactly as if it had been detected that way.
    // Proves the retag actually reaches the report rather than
    // being carried and ignored.
    let (out, _) = review_and_apply(|audit, edits| {
        let id = ordered(audit)[0];
        edits.edit(Edit::Retag(Retag::<Text> {
            id,
            label: Some(LabelRef::new("not_covered_by_policy")),
            location: None,
            reason: Some("wrong label".to_owned()),
        }));
    })
    .await;

    assert!(
        out.contains("alice@example.com"),
        "retagged out of the policy's scope, so nothing redacts it: {out}",
    );
}

#[tokio::test]
async fn unhandled_is_empty_when_the_policy_covered_everything() {
    // The policy scopes `email_address` and erases it, and the
    // sample carries nothing else, so every detection was acted on.
    let (_, report) = review_and_apply(|_, _| {}).await;

    assert!(
        unmatched(&report).is_empty(),
        "every detection carries a Selection: {:?}",
        unmatched(&report),
    );
}

#[tokio::test]
async fn unhandled_names_a_detection_no_policy_acted_on() {
    // A policy that scopes a label but carries no operator: the
    // recognizers find the entity, and nothing picks an operator
    // for it. That is the shape of a policy set that misses a
    // modality — the detection survives into the output with no
    // record of why.
    let detect_only = Policy {
        // No operator: the label is scoped and nothing acts on it.
        fallback: None,
        ..policy()
    };
    let engine = Engine::new(Provider::new(Deployment::default()));
    let audit = engine
        .analyze(
            doc(),
            std::slice::from_ref(&detect_only),
            &RequestContext::new(),
        )
        .await
        .expect("analyze")
        .audit;

    let unhandled = audit.unhandled();
    assert!(
        !unhandled.is_empty(),
        "an unredacted detection is reported, not silent",
    );
    // The sole document is itself a part, so reading the
    // single-document shorthand *and* walking the part tree would
    // report every entity of a one-document report twice.
    let mut ids: Vec<_> = unhandled.iter().map(|u| u.entity_id).collect();
    let found = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(
        found,
        ids.len(),
        "each unhandled entity is named once: {unhandled:?}",
    );
    assert!(
        unhandled.iter().all(|u| u.modality == "text"),
        "named by modality: {unhandled:?}",
    );
    assert!(
        unhandled.iter().any(|u| u.label == "email_address"),
        "and by label: {unhandled:?}",
    );
}

#[tokio::test]
async fn unhandled_reaches_into_container_parts() {
    // A DOCX's embedded image is exactly where a text-only policy
    // leaves something behind, so reading the body alone would miss
    // the case this method exists for.
    use elide::PartId;
    use elide::audit::recognition::{Pattern, PatternRule};
    use elide::entity::{Entity, LabelRef};
    use elide::modality::text::{Text, TextLocation};
    use elide::primitive::{ComponentId, Confidence};
    use elide::report::Report;
    use elide_provider::{CodecParams, DocumentContext};

    let detection = |label: &str| {
        let location = TextLocation::inline(0..4);
        Entity::new(
            Confidence::MAX,
            Pattern::new(
                ComponentId::new("probe", "1"),
                LabelRef::new(label),
                location,
                PatternRule::default(),
            ),
        )
    };

    // A document detection and a nested-part detection, neither
    // acted on.
    let audit = Audit {
        recognition: Vec::new(),
        report: Report::new()
            .insert_part::<Text>(PartId::leaf(DOCUMENT), vec![detection("email_address")])
            .insert_part::<Text>(
                PartId::leaf(DOCUMENT).child("word/embedded.txt"),
                vec![detection("phone_number")],
            ),
        source: Sha256::of(SAMPLE),
        context: DocumentContext::default(),
        codec: CodecParams::default(),
        selection: Default::default(),
    };

    let unhandled = audit.unhandled();
    let labels: Vec<&str> = unhandled.iter().map(|u| u.label.as_str()).collect();
    assert!(
        labels.contains(&"phone_number"),
        "a part's unredacted detection is reported: {labels:?}",
    );
    assert!(
        labels.contains(&"email_address"),
        "alongside the body's: {labels:?}",
    );
}

/// A document renamed between the two passes is refused, not
/// silently returned unredacted.
///
/// The name roots every part path in the report, and elide matches
/// a document to its entities by it: a name the report does not
/// carry matches nothing, and elide skips that document rather
/// than failing. Without the guard this call hands back the
/// original bytes with a clean `Ok` — the exact "you believe it is
/// clean" fault the no-document check exists to prevent, reached by
/// a different route.
#[tokio::test]
async fn anonymize_rejects_a_document_renamed_since_analyze() {
    let engine = Engine::new(Provider::new(Deployment::default()));
    let policy = policy();
    let audit = engine
        .analyze(doc(), std::slice::from_ref(&policy), &RequestContext::new())
        .await
        .expect("analyze")
        .audit;

    // Same bytes, different name.
    let renamed = Document::new("renamed.txt", Bytes::from_static(SAMPLE));
    let Err(err) = engine
        .anonymize(
            renamed,
            audit,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REVIEWER),
        )
        .await
    else {
        panic!("a renamed document must not come back reported as redacted");
    };
    assert_eq!(err.kind(), ErrorKind::Configuration, "{err}");
    assert!(
        err.to_string().contains("renamed.txt") && err.to_string().contains(DOCUMENT),
        "the error names both what was sent and what the audit holds: {err}",
    );
}

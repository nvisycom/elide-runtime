//! The three things a reviewer can do to a detection, end to end through a
//! stateless JSON round-trip.
//!
//! Each action has one home, and this asserts each reaches apply: `suppress`
//! leaves an entity alone, `include` redacts one recognition missed, and
//! `review` swaps the operator the policy would have used. The round-trip is
//! the point: a host persists the pending report and posts it back, so a
//! decision that does not survive serialization is a decision silently dropped.

mod support;

use elide::ErrorKind;
use elide::audit::{Actor, AuditKind};
use elide::entity::{Entity, Label, LabelRef};
use elide::modality::image::{Image, ImageLocation};
use elide::modality::text::{Text, TextLocation};
use elide::primitive::{BoundingBox, Confidence, Point};
use elide::redaction::Attribution;
use elide_runtime::certificate::{Disclosure, Finding};
use elide_runtime::file::Document;
use elide_runtime::provider::RequestContext;
use elide_runtime::review::{Add, Edit, EditError, EditSet, Retag, Suppress};
use elide_runtime::{AnonymizeRequest, AnonymizedDocument, PendingReport, Replay, Source};
use elide_runtime_governance::policy::Policy;
use elide_runtime_governance::recognition::{CustomMatcher, MatchOn, Recognition};
use support::{
    REVIEWER, RootPart, SAMPLE_NAME, analyze, analyze_with, anonymize, assert_err, body, engine,
    removing, round_trip, scoped, suppress,
};
use uuid::Uuid;

/// The sample this file reviews. Not the shared sample: these tests need two
/// addresses and a span no recognizer flags.
const SAMPLE: &[u8] = b"Email alice@example.com or bob@example.com. Case SECRET-9 open.";
const POLICY_ID: uuid::Uuid = uuid::Uuid::from_u128(0x0123_4567_89ab_7000_8000_0000_0000_0042);

/// Byte range of `needle` in the sample, so a hand-built entity lands on a real
/// span instead of a hardcoded offset.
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
        ..removing(scoped("sweep", "contact", &["email_address"]))
    }
}

/// The sample, as a document.
fn doc() -> Document {
    support::doc(SAMPLE_NAME, SAMPLE)
}

/// Analyze, collect reviewer edits, apply them, then round-trip the pending
/// report through JSON before anonymizing: the path a stateless host actually
/// takes.
async fn review_and_apply(
    review: impl FnOnce(&PendingReport, &mut EditSet),
) -> (String, AnonymizedDocument) {
    let out = anonymize_reviewed(review)
        .await
        .expect("anonymize succeeds");
    (body(&out), out)
}

/// [`review_and_apply`], returning what anonymize answers, refusal included.
async fn anonymize_reviewed(
    review: impl FnOnce(&PendingReport, &mut EditSet),
) -> elide::Result<AnonymizedDocument> {
    let engine = engine();
    let policies = [policy()];
    let mut pending = analyze(&engine, doc(), &policies).await;

    // The reviewer's edits are the caller's own value; applying
    // them amends the report, and the pending report carries the amended
    // detections onward.
    let mut edits = EditSet::default();
    review(&pending, &mut edits);
    edits
        .apply(&mut pending.report, REVIEWER)
        .expect("edits apply to this report");

    let posted_back = round_trip(&pending);
    engine
        .anonymize(
            doc(),
            posted_back,
            &AnonymizeRequest::new(&policies, REVIEWER),
        )
        .await
}

/// Every finding `anonymized`'s certificate discloses because no rule of the
/// policy matched it: what passed through unredacted with nothing recording
/// why.
fn unmatched(anonymized: &AnonymizedDocument) -> Vec<Finding> {
    anonymized
        .certificate
        .disclosed
        .clone()
        .into_iter()
        .filter(|disclosed| matches!(disclosed.why, Disclosure::Unchosen))
        .map(|disclosed| disclosed.finding)
        .collect()
}

/// Body finding ids in document order, so index 0 is the first entity in the
/// text rather than whatever order the recognizer emitted. Decisions key by id,
/// so this is what a caller indexes. Detection drops stay in the report,
/// suppressed, and are left out.
fn ordered(pending: &PendingReport) -> Vec<Uuid> {
    let mut entities: Vec<&Entity<Text>> = pending
        .report
        .text_entities()
        .iter()
        .filter(|e| !e.is_dropped())
        .collect();
    entities.sort_by_key(|e| e.location().range().map(|r| r.start).unwrap_or(usize::MAX));
    entities.iter().map(|e| e.id()).collect()
}

/// The body entity `id`, for asserting on its trail.
fn entity<R: RootPart>(report: &R, id: Uuid) -> &Entity<Text> {
    report
        .text_entities()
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
    let (out, anonymized) = review_and_apply(|pending, edits| {
        let id = ordered(pending)[0];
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
    let suppressed = anonymized
        .report
        .text_entities()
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
            part: Vec::new(),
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
async fn an_add_under_a_label_no_policy_scopes_is_refused() {
    // A policy acts only on the labels it scopes, so nothing could redact
    // this addition: it would ship though the reviewer marked it to go.
    // Anonymize refuses it rather than guess an operator.
    assert_err!(
        anonymize_reviewed(|_, edits| {
            edits.edit(Edit::Add(Add::<Text> {
                label: LabelRef::new("unresolved"),
                location: span_of(b"SECRET-9"),
                part: Vec::new(),
                reason: None,
            }));
        })
        .await,
        ErrorKind::Configuration,
        "`unresolved`, a label no policy scopes",
        "an addition nothing can redact must be refused"
    );
}

#[tokio::test]
async fn include_stamps_manual_provenance() {
    let engine = engine();
    let policies = [policy()];
    let mut pending = analyze(&engine, doc(), &policies).await;

    let before = ordered(&pending);
    let mut edits = EditSet::default();
    edits.edit(Edit::Add(Add::<Text> {
        label: LabelRef::new("email_address"),
        location: span_of(b"SECRET-9"),
        part: Vec::new(),
        reason: None,
    }));
    edits
        .apply(&mut pending.report, REVIEWER)
        .expect("the add applies");
    let id = ordered(&pending)
        .into_iter()
        .find(|id| !before.contains(id))
        .expect("the add included an entity");

    let birth = &entity(&pending.report, id).audit().events()[0];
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
    let engine = engine();
    let policies = [policy()];
    let mut pending = analyze(&engine, doc(), &policies).await;

    let mut edits = EditSet::default();
    edits.edit(Edit::Add(Add::<Image> {
        label: LabelRef::new("person_name"),
        location: ImageLocation::new(BoundingBox::new(Point::new(0.0, 0.0), Point::new(4.0, 4.0))),
        part: Vec::new(),
        reason: None,
    }));
    assert!(
        matches!(
            edits.apply(&mut pending.report, REVIEWER),
            Err(EditError::UnknownPart { .. })
        ),
        "an image entity cannot join a text document",
    );
}

#[tokio::test]
async fn several_edits_compose_in_one_pass() {
    let (out, _) = review_and_apply(|pending, edits| {
        let ids = ordered(pending);
        edits.edit(Edit::<Text>::Suppress(Suppress {
            id: ids[0],
            reason: Some("false positive".to_owned()),
        }));
        edits.edit(Edit::Retag(Retag::<Text> {
            id: ids[1],
            label: None,
            location: Some(span_of(b"bob")),
            reason: None,
        }));
        edits.edit(Edit::Add(Add::<Text> {
            label: LabelRef::new("email_address"),
            location: span_of(b"SECRET-9"),
            part: Vec::new(),
            reason: None,
        }));
    })
    .await;

    assert!(out.contains("alice@example.com"), "suppressed: {out}");
    assert!(
        out.contains(" or @example.com."),
        "relocated to the name alone, so only it goes: {out}",
    );
    assert!(!out.contains("SECRET-9"), "included and redacted: {out}");
}

#[tokio::test]
async fn analyze_records_the_policy_pick_for_review() {
    // The point of the pick pass: a reviewer must be able to see
    // *what would happen and why* before overriding anything.
    let engine = engine();
    let policies = [policy()];
    let pending = analyze(&engine, doc(), &policies).await;

    let posted_back = round_trip(&pending);

    for entity in posted_back
        .report
        .text_entities()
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
    let engine = engine();
    let policies = [policy()];
    let mut pending = analyze(&engine, doc(), &policies).await;

    let target = ordered(&pending)[0];
    assert!(
        entity(&pending.report, target)
            .audit()
            .selection()
            .is_some(),
        "precondition: analyze recorded a pick",
    );

    suppress(&mut pending, target, Some("false positive"));
    let anonymized = anonymize(&engine, doc(), pending, &policies, REVIEWER).await;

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
    let engine = engine();
    let policies = [policy()];
    let mut pending = analyze(&engine, doc(), &policies).await;

    let target = ordered(&pending)[0];
    suppress(&mut pending, target, None);
    let anonymized = anonymize(&engine, doc(), pending, &policies, REVIEWER).await;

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
    // event — elide mints the id and stamps the a human origin.
    let (out, anonymized) = review_and_apply(|_, edits| {
        edits.edit(Edit::Add(Add::<Text> {
            label: LabelRef::new("email_address"),
            location: span_of(b"SECRET-9"),
            part: Vec::new(),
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
        unmatched(&anonymized).is_empty(),
        "a redacted addition is not left unmatched: {:?}",
        unmatched(&anonymized),
    );
    assert!(
        !out.contains("SECRET-9"),
        "a reviewer-added entity is redacted by the policy set: {out}",
    );

    let added = anonymized
        .report
        .text_entities()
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
async fn a_retag_out_of_every_scope_is_refused() {
    // Retagged into a label no policy scopes, a detection would reach no
    // rule or fallback and ship unredacted: a relabel would quietly do
    // what only a suppression should. Anonymize refuses it, which also
    // proves the retag reaches the report rather than being carried and
    // ignored.
    assert_err!(
        anonymize_reviewed(|pending, edits| {
            edits.edit(Edit::Retag(Retag::<Text> {
                id: ordered(pending)[0],
                label: Some(LabelRef::new("not_covered_by_policy")),
                location: None,
                reason: Some("wrong label".to_owned()),
            }));
        })
        .await,
        ErrorKind::Configuration,
        "`not_covered_by_policy`, a label no policy scopes",
        "a relabel nothing can redact must be refused"
    );
}

#[tokio::test]
async fn a_retag_out_of_every_scope_is_kept_once_suppressed() {
    // Keeping an entity is what a suppression says, so the relabel no
    // longer matters and the entity is left alone.
    let (out, _) = review_and_apply(|pending, edits| {
        let id = ordered(pending)[0];
        edits.edit(Edit::Retag(Retag::<Text> {
            id,
            label: Some(LabelRef::new("not_covered_by_policy")),
            location: None,
            reason: None,
        }));
        edits.edit(Edit::<Text>::Suppress(Suppress {
            id,
            reason: Some("not personal data".to_owned()),
        }));
    })
    .await;

    assert!(out.contains("alice@example.com"), "kept: {out}");
}

#[tokio::test]
async fn unhandled_is_empty_when_the_policy_covered_everything() {
    // The policy scopes `email_address` and erases it, and the
    // sample carries nothing else, so every detection was acted on.
    let (_, anonymized) = review_and_apply(|_, _| {}).await;

    assert!(
        unmatched(&anonymized).is_empty(),
        "every detection carries a Selection: {:?}",
        unmatched(&anonymized),
    );
}

#[tokio::test]
async fn unhandled_names_a_detection_no_policy_acted_on() {
    // The request introduces a label and a matcher for it, and no policy
    // scopes it: the matcher finds the entity, and no policy can pick an
    // operator for it, so it would survive into the output.
    let request = RequestContext::new().with_recognition([Recognition {
        custom: vec![Label::new("case_reference", "Case reference")],
        matchers: vec![CustomMatcher {
            label: LabelRef::new("case_reference"),
            name: "case-reference".into(),
            confidence: Confidence::clamped(0.9),
            match_on: MatchOn::Pattern {
                pattern: r"SECRET-\d".to_owned(),
            },
        }],
    }]);
    let pending = analyze_with(&engine(), doc(), &[policy()], &request).await;

    let unhandled = pending.unhandled();
    assert!(
        !unhandled.is_empty(),
        "an unredacted detection is reported, not silent",
    );
    // Each entity is reported once, under the part holding it.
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
        unhandled.iter().all(|u| u.label == "case_reference"),
        "and by label, the scoped addresses being handled: {unhandled:?}",
    );
}

#[tokio::test]
async fn unhandled_reaches_into_container_parts() {
    // An entity no policy acted on can sit in a DOCX's embedded
    // image as well as its body, so reading the body alone would
    // miss it.
    use elide::PartId;
    use elide::audit::AuditHash;
    use elide::audit::recognition::{Pattern, PatternRule};
    use elide::primitive::{ComponentId, Confidence};
    use elide::report::Report;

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
    let pending = PendingReport {
        report: Report::new([SAMPLE].digest())
            .insert_part::<Text>(PartId::root(), vec![detection("email_address")])
            .insert_part::<Text>(
                PartId::leaf("word/embedded.txt"),
                vec![detection("phone_number")],
            ),
        source: Source::of(SAMPLE).expect("a source"),
        replay: Replay::default(),
    };

    let unhandled = pending.unhandled();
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

/// A document renamed between the two passes still redacts: the pending report
/// is tied to the bytes analyzed, not to what the file is called, and the
/// certificate records the name it was given now.
#[tokio::test]
async fn anonymize_redacts_a_document_renamed_since_analyze() {
    let engine = engine();
    let policies = [policy()];
    let pending = analyze(&engine, doc(), &policies).await;

    // Same bytes, different name.
    let renamed = support::doc("renamed.txt", SAMPLE);
    let out = anonymize(&engine, renamed, pending, &policies, REVIEWER).await;
    assert!(
        !body(&out).contains("@example.com"),
        "the renamed document is redacted: {}",
        body(&out),
    );
    assert_eq!(out.certificate.document.name, "renamed.txt");
}

#[tokio::test]
async fn anonymize_refuses_a_document_read_as_another_format() {
    let engine = engine();
    let policies = [policy()];
    let pending = analyze(&engine, doc(), &policies).await;

    // Same bytes, read as CSV: other content, which the pending report's
    // offsets would land on.
    let csv = support::doc("sample.csv", SAMPLE);
    assert_err!(
        engine
            .anonymize(csv, pending, &AnonymizeRequest::new(&policies, REVIEWER))
            .await,
        ErrorKind::Configuration,
        "but the pending report was analyzed as",
        "a document read as another format must be refused"
    );
}

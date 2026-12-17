//! Hidden content end to end: analyze lists every property and collaboration
//! item, marked sensitive or not; a reviewer removes, keeps, or
//! removes all; anonymize does exactly what the preview said.
//!
//! Every test goes through a serialized pending report between the passes, the
//! path a stateless host takes, so the flagged items and the reviewer's
//! decisions have to survive it.

mod support;

use elide::content::{ContentDisposition, ContentKind, HiddenContentPolicy};
use elide::entity::LabelRef;
use elide::modality::text::Text;
use elide_runtime::certificate::Certificate;
use elide_runtime::file::Document;
use elide_runtime::provider::RequestContext;
use elide_runtime::review::{
    Edit, EditError, EditSet, HiddenChoice, HiddenChoices, HiddenItem, Removal, RemoveAll, Suppress,
};
use elide_runtime::{Engine, PendingReport};
use elide_runtime_governance::policy::Policy;
use support::{
    REVIEWER, analyze_with, anonymize, body, doc, engine, round_trip, scoped, zip_entry,
};

/// A page carrying three hidden items: an author `<meta>` naming a person, a
/// description `<meta>` holding an address, and a reviewer's HTML comment.
const PAGE: &[u8] = b"<html><head>\
    <meta name=\"author\" content=\"Ada Lovelace\">\
    <meta name=\"description\" content=\"write to ada@example.com\">\
    <title>Plan</title></head>\
    <body><!-- reviewer note: call back --><p>Hello</p></body></html>";

/// A DOCX whose core properties name its last editor and carry its created and
/// modified dates, and whose extended properties name a template.
const PROPERTIES_DOCX: &[u8] = include_bytes!("testdata/properties.docx");

/// The last editor `PROPERTIES_DOCX` names.
const EDITOR: &str = "Ada Lovelace";

/// When `PROPERTIES_DOCX` says it was created.
const CREATED: &str = "2021-11-24T18:48:00";

fn page() -> Document {
    doc("page.html", PAGE)
}

fn docx() -> Document {
    doc("plan.docx", PROPERTIES_DOCX)
}

/// The hidden-content policy these tests analyze under: metadata and
/// collaboration flagged for review, the rest stripped as by default.
fn flagging() -> HiddenContentPolicy {
    HiddenContentPolicy::default()
        .with_kinds(ContentKind::METADATA, ContentDisposition::Flag)
        .with_kinds(ContentKind::COLLABORATION, ContentDisposition::Flag)
}

/// Analyze `document` under `policies`, flagging as [`flagging`] says.
async fn analyze(engine: &Engine, document: Document, policies: &[Policy]) -> PendingReport {
    let request = RequestContext::new().with_hidden_content_policy(flagging());
    analyze_with(engine, document, policies, &request).await
}

/// A policy whose catalog is `labels` and that redacts nothing by rule: what
/// happens to hidden content is the plan's alone.
fn catalog(labels: &[&str]) -> Policy {
    scoped("hidden", "sensitive", labels)
}

/// Analyze `document`, apply what `review` records, and serialize the pending
/// report and read it back, as a host stores one between passes.
async fn reviewed(
    engine: &Engine,
    document: Document,
    policy: &Policy,
    review: impl FnOnce(&[HiddenItem], &mut EditSet),
) -> Result<PendingReport, EditError> {
    let policies = std::slice::from_ref(policy);
    let mut pending = analyze(engine, document, policies).await;
    let items = pending
        .hidden_content(policies)
        .expect("the preview compiles");
    let mut edits = EditSet::default();
    review(&items, &mut edits);
    edits.apply(&mut pending.report, REVIEWER)?;
    Ok(round_trip(&pending))
}

/// The page, reviewed by `review` under `policy`, anonymized.
async fn page_after(policy: &Policy, review: impl FnOnce(&[HiddenItem], &mut EditSet)) -> String {
    let engine = engine();
    let pending = reviewed(&engine, page(), policy, review)
        .await
        .expect("the review applies");
    let policies = std::slice::from_ref(policy);
    body(&anonymize(&engine, page(), pending, policies, REVIEWER).await)
}

/// The docx, reviewed by `review` under `policy`, anonymized: its output core
/// properties.
async fn core_after(policy: &Policy, review: impl FnOnce(&[HiddenItem], &mut EditSet)) -> String {
    let engine = engine();
    let pending = reviewed(&engine, docx(), policy, review)
        .await
        .expect("the review applies");
    let policies = std::slice::from_ref(policy);
    let out = anonymize(&engine, docx(), pending, policies, REVIEWER).await;
    let core = zip_entry(&out.document.bytes, "docProps/core.xml");
    String::from_utf8(core).expect("core properties are utf-8")
}

/// The property its format names `segment`.
fn property<'a>(items: &'a [HiddenItem], segment: &str) -> &'a HiddenItem {
    items
        .iter()
        .find(|item| item.segment.as_deref() == Some(segment))
        .unwrap_or_else(|| panic!("no `{segment}` property in {items:?}"))
}

/// The page's collaboration item: its comment.
fn comment(items: &[HiddenItem]) -> &HiddenItem {
    items
        .iter()
        .find(|item| item.kind == ContentKind::Comment)
        .unwrap_or_else(|| panic!("no comment in {items:?}"))
}

#[tokio::test]
async fn the_preview_marks_each_item_by_label_or_value() {
    let engine = engine();
    let policy = catalog(&["email_address"]);
    let pending = reviewed(&engine, page(), &policy, |_, _| {})
        .await
        .expect("no review");
    let items = pending
        .hidden_content(std::slice::from_ref(&policy))
        .expect("the preview compiles");

    assert_eq!(items.len(), 3, "author, description, comment: {items:?}");
    assert_eq!(
        property(&items, "author").removal,
        None,
        "the catalog does not declare person_name, so the author stays",
    );
    assert_eq!(
        property(&items, "description").removal,
        Some(Removal::Value),
        "the description holds an address the catalog declares",
    );
    assert_eq!(
        comment(&items).removal,
        None,
        "the comment holds nothing found"
    );

    let policy = catalog(&["email_address", "person_name"]);
    let items = pending
        .hidden_content(std::slice::from_ref(&policy))
        .expect("the preview compiles");
    assert_eq!(
        property(&items, "author").removal,
        Some(Removal::Label),
        "declared, the author's label makes it sensitive",
    );
}

#[tokio::test]
async fn anonymize_removes_the_sensitive_items_and_keeps_the_rest() {
    let html = page_after(&catalog(&["email_address"]), |_, _| {}).await;

    assert!(!html.contains("ada@example.com"), "removed; got: {html}");
    assert!(html.contains("Ada Lovelace"), "kept; got: {html}");
    assert!(html.contains("reviewer note"), "kept; got: {html}");
}

#[tokio::test]
async fn a_reviewer_removes_one_item_and_keeps_another() {
    let html = page_after(&catalog(&["email_address"]), |items, edits| {
        edits.hidden = HiddenChoices::default()
            .remove(HiddenChoice::new(comment(items).id).because("internal note"))
            .keep(HiddenChoice::new(property(items, "description").id))
            .into();
    })
    .await;

    assert!(!html.contains("reviewer note"), "removed; got: {html}");
    assert!(
        html.contains("write to ada@example.com"),
        "kept; got: {html}"
    );
    assert!(html.contains("Ada Lovelace"), "untouched; got: {html}");
}

#[tokio::test]
async fn remove_all_removes_every_item() {
    let html = page_after(&catalog(&["email_address"]), |_, edits| {
        edits.hidden = RemoveAll::because("publishing externally").into();
    })
    .await;

    assert!(!html.contains("Ada Lovelace"), "removed; got: {html}");
    assert!(!html.contains("ada@example.com"), "removed; got: {html}");
    assert!(!html.contains("reviewer note"), "removed; got: {html}");
    assert!(html.contains("Hello"), "the body stays; got: {html}");
}

#[tokio::test]
async fn office_properties_follow_the_same_plan() {
    // The editor is a person, which this catalog declares; the dates
    // and the template are not sensitive and stay.
    let core = core_after(&catalog(&["person_name"]), |items, _| {
        let editor = property(items, "cp:lastModifiedBy");
        assert_eq!(editor.removal, Some(Removal::Label));
    })
    .await;
    assert!(!core.contains(EDITOR), "removed; got: {core}");
    assert!(core.contains(CREATED), "kept; got: {core}");

    let core = core_after(&catalog(&["email_address"]), |_, _| {}).await;
    assert!(core.contains(EDITOR), "not declared, kept; got: {core}");

    let core = core_after(&catalog(&["email_address"]), |_, edits| {
        edits.hidden = RemoveAll::default().into();
    })
    .await;
    assert!(!core.contains(EDITOR), "removed; got: {core}");
    assert!(!core.contains(CREATED), "removed; got: {core}");
}

#[tokio::test]
async fn contradictory_or_misdirected_decisions_are_rejected() {
    let engine = engine();
    let policy = catalog(&["email_address"]);

    let err = reviewed(&engine, page(), &policy, |items, edits| {
        let id = comment(items).id;
        edits.hidden = HiddenChoices::default()
            .remove(HiddenChoice::new(id))
            .keep(HiddenChoice::new(id))
            .into();
    })
    .await
    .err()
    .expect("remove and keep answer the same item differently");
    assert!(
        matches!(err, EditError::Contradiction { .. }),
        "got {err:?}"
    );

    let stale = uuid::Uuid::now_v7();
    let err = reviewed(&engine, page(), &policy, |_, edits| {
        edits.hidden = HiddenChoices::default()
            .remove(HiddenChoice::new(stale))
            .into();
    })
    .await
    .err()
    .expect("the id names no hidden item");
    assert_eq!(err, EditError::NotHiddenContent { entity_id: stale });
}

#[tokio::test]
async fn a_removed_item_goes_whole_whatever_the_policy_does_to_its_finding() {
    use elide_runtime_governance::redaction::{Fallback, TextRedaction};

    let policy = Policy {
        fallback: Fallback {
            text: TextRedaction::Replace {
                template: "[EMAIL]".into(),
            },
            ..Fallback::default()
        },
        ..catalog(&["email_address"])
    };
    let html = page_after(&policy, |_, _| {}).await;

    assert!(
        !html.contains("write to"),
        "the item goes whole; got: {html}"
    );
    assert!(!html.contains("ada@example.com"), "removed; got: {html}");
}

#[tokio::test]
async fn a_review_previews_unapplied_as_it_reads_applied() {
    let engine = engine();
    let policy = catalog(&["email_address"]);
    let policies = std::slice::from_ref(&policy);
    let mut pending = analyze(&engine, page(), policies).await;
    let before = pending
        .hidden_content(policies)
        .expect("the preview compiles");
    let edits = EditSet {
        hidden: HiddenChoices::default()
            .remove(HiddenChoice::new(comment(&before).id))
            .keep(HiddenChoice::new(property(&before, "description").id))
            .into(),
        ..EditSet::default()
    };

    let previewed = pending
        .hidden_content_after(policies, &edits)
        .expect("the review previews");
    assert_eq!(
        pending
            .hidden_content(policies)
            .expect("the preview compiles"),
        before,
        "the preview leaves the report as it was"
    );
    assert_ne!(previewed, before, "the review changes the plan");

    edits
        .apply(&mut pending.report, REVIEWER)
        .expect("the review applies");
    let applied = pending
        .hidden_content(policies)
        .expect("the preview compiles");
    assert_eq!(previewed, applied);
}

#[tokio::test]
async fn the_latest_review_decides_an_item() {
    let engine = engine();
    let policy = catalog(&["email_address"]);
    let decide = |pending: &mut PendingReport, edits: EditSet| {
        edits
            .apply(&mut pending.report, REVIEWER)
            .expect("the review applies");
    };
    let policies = std::slice::from_ref(&policy);
    let mut pending = analyze(&engine, page(), policies).await;
    let items = pending
        .hidden_content(policies)
        .expect("the preview compiles");
    let description = property(&items, "description").id;

    // A first review keeps the description, a second removes it.
    let mut keep = EditSet::default();
    keep.hidden = HiddenChoices::default()
        .keep(HiddenChoice::new(description))
        .into();
    decide(&mut pending, keep);
    let mut remove = EditSet::default();
    remove.hidden = HiddenChoices::default()
        .remove(HiddenChoice::new(description))
        .into();
    decide(&mut pending, remove);
    let html = body(&anonymize(&engine, page(), round_trip(&pending), policies, REVIEWER).await);
    assert!(
        !html.contains("write to"),
        "the later removal wins; got: {html}"
    );

    // A third keeps it again, over the removal.
    let mut keep = EditSet::default();
    keep.hidden = HiddenChoices::default()
        .keep(HiddenChoice::new(description))
        .into();
    decide(&mut pending, keep);
    let items = pending
        .hidden_content(policies)
        .expect("the preview compiles");
    assert!(property(&items, "description").kept_by_reviewer);
    let html = body(&anonymize(&engine, page(), pending, policies, REVIEWER).await);
    assert!(
        html.contains("write to ada@example.com"),
        "the later keep wins, and keeps the item whole; got: {html}"
    );
}

#[tokio::test]
async fn an_item_is_decided_through_hidden_alone() {
    let engine = engine();
    let policy = catalog(&["email_address"]);
    let err = reviewed(&engine, page(), &policy, |items, edits| {
        edits.edit(Edit::<Text>::Suppress(Suppress {
            id: comment(items).id,
            reason: None,
        }));
    })
    .await
    .err()
    .expect("a suppress of a hidden item is rejected");
    assert!(
        matches!(err, EditError::HiddenContentItem { .. }),
        "got {err:?}"
    );
}

/// The page analyzed under a request treating its hidden content as `policy`
/// says, and its preview under `catalog`.
async fn page_under(
    engine: &Engine,
    catalog: &Policy,
    policy: HiddenContentPolicy,
) -> (PendingReport, Vec<HiddenItem>) {
    let policies = std::slice::from_ref(catalog);
    let request = RequestContext::new().with_hidden_content_policy(policy);
    let pending = round_trip(&analyze_with(engine, page(), policies, &request).await);
    let items = pending
        .hidden_content(policies)
        .expect("the preview compiles");
    (pending, items)
}

#[tokio::test]
async fn a_request_strips_what_its_policy_says_and_anonymize_decodes_alike() {
    let engine = engine();
    let policy = catalog(&["email_address"]);
    let stripping = flagging().with_kinds(ContentKind::COLLABORATION, ContentDisposition::Strip);
    let (pending, items) = page_under(&engine, &policy, stripping).await;

    assert!(
        items.iter().all(|item| item.kind != ContentKind::Comment),
        "a stripped comment is no item: {items:?}"
    );
    assert!(
        pending
            .report
            .parts()
            .stripped()
            .any(|stripped| stripped.kind == ContentKind::Comment),
        "the report records the comment it stripped"
    );

    // Anonymize is handed no policy: it decodes under the report's.
    let policies = std::slice::from_ref(&policy);
    let html = body(&anonymize(&engine, page(), pending, policies, REVIEWER).await);
    assert!(!html.contains("reviewer note"), "stripped; got: {html}");
    assert!(
        html.contains("Ada Lovelace"),
        "flagged and kept; got: {html}"
    );
}

#[tokio::test]
async fn scanned_properties_are_detected_like_the_body_and_listed_as_nothing() {
    let engine = engine();
    let policy = catalog(&["email_address"]);
    let scanning = flagging().with_kinds(ContentKind::METADATA, ContentDisposition::Scan);
    let (pending, items) = page_under(&engine, &policy, scanning).await;

    assert!(
        items.iter().all(|item| item.kind == ContentKind::Comment),
        "only the flagged comment is an item: {items:?}"
    );
    assert!(
        pending
            .report
            .parts()
            .entities()
            .any(|found| found.entity().label().as_str() == "email_address"),
        "the address in the description is found"
    );
}

/// The certificate for `document`, its hidden content all removed under
/// `policy`.
async fn certificate_after(document: impl Fn() -> Document, policy: &Policy) -> Certificate {
    let engine = engine();
    let pending = reviewed(&engine, document(), policy, |_, edits| {
        edits.hidden = RemoveAll::because("publishing externally").into();
    })
    .await
    .expect("the review applies");
    let policies = std::slice::from_ref(policy);
    anonymize(&engine, document(), pending, policies, REVIEWER)
        .await
        .certificate
}

#[tokio::test]
async fn a_certificate_names_a_flagged_label_the_request_did_not_scope() {
    let certificate = certificate_after(page, &catalog(&["email_address"])).await;

    // The author's format labels it a person, which this catalog leaves out.
    let person = LabelRef::from("person_name");
    assert!(
        certificate
            .withheld
            .iter()
            .any(|item| item.finding.label == person),
        "the author is withheld: {:?}",
        certificate.withheld,
    );
    assert_eq!(certificate.label_name(&person), "person name");
}

#[tokio::test]
async fn a_certificate_counts_hidden_content_by_kind_apart_from_the_findings() {
    let certificate = certificate_after(page, &catalog(&["email_address"])).await;

    // The author, the description, and the comment, each flagged, then
    // removed: findings with a kind.
    let hidden = certificate.hidden_by_kind();
    let redacted = |kind| hidden.get(&kind).map(|count| count.redacted);
    assert_eq!(redacted(ContentKind::Properties), Some(2), "{hidden:?}");
    assert_eq!(redacted(ContentKind::Comment), Some(1), "{hidden:?}");
    assert!(
        hidden.values().all(|count| count.kept == 0),
        "nothing kept: {hidden:?}"
    );
    // Detection found the address in the description: a finding with no
    // kind, counted by label.
    let email = LabelRef::from("email_address");
    assert_eq!(
        certificate
            .withheld_by_label()
            .into_iter()
            .collect::<Vec<_>>(),
        [(&email, 1)],
    );
}

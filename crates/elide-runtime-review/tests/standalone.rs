//! Everything a consumer can do with this crate and `elide` alone:
//! build a report, deserialize edits from a request body, validate
//! them, and land them on the report.
//!
//! No engine, no provider, no pipeline — if this file compiles, the
//! crate stands on its own.

use elide::PartId;
use elide::audit::recognition::{Pattern, PatternRule};
use elide::audit::review::ManualIntent;
use elide::audit::{Actor, AuditKind};
use elide::entity::{Entity, LabelRef};
use elide::modality::image::{Image, ImageLocation};
use elide::modality::text::{Text, TextLocation};
use elide::primitive::{BoundingBox, ComponentId, Confidence, Point};
use elide::redaction::Attribution;
use elide::report::Report;
use elide_runtime_review::{Add, Edit, EditError, EditSet, Retag, Suppress};
use uuid::Uuid;

fn entity(label: &str, at: (usize, usize)) -> Entity<Text> {
    let location = TextLocation::inline(at.0..at.1);
    Entity::new(
        Confidence::MAX,
        Pattern::new(
            ComponentId::new("probe", "1"),
            LabelRef::new(label),
            location,
            PatternRule::default(),
        ),
    )
}

/// The reviewer every test applies as.
const REVIEWER: &str = "alice";

/// The entities of `report`'s document.
fn entities(report: &Report) -> &[Entity<Text>] {
    report
        .parts()
        .get::<Text>(&document())
        .map(|part| part.entities())
        .expect("text body")
}

/// The one document these reports hold. Since elide unified the
/// body into the part tree, a document is a named depth-1 part and
/// anything it embeds is a child of it.
const DOCUMENT: &str = "report.docx";

fn document() -> PartId {
    PartId::leaf(DOCUMENT)
}

fn report_with_one() -> (Report, Uuid) {
    let e = entity("email_address", (0, 5));
    let id = e.id();
    (Report::new().insert_part::<Text>(document(), vec![e]), id)
}

#[test]
fn edits_deserialize_from_a_request_body() {
    // The shape an HTTP layer receives, with no engine in scope.
    let body = r#"{
        "text": [
            {"op": "suppress", "id": "01958ccd-0000-7000-8000-000000000001",
             "reason": "false positive"},
            {"op": "add", "label": "phone_number",
             "location": {
                 "kind": "source",
                 "refs": [{"range": {"start": 200, "end": 215},
                           "part": "word/document.xml"}]
             }}
        ]
    }"#;
    let edits: EditSet = serde_json::from_str(body).expect("edits deserialize");
    assert_eq!(edits.len(), 2);

    // A reviewer selecting rendered text in a container has raw
    // file bytes, not a decoded offset, so the location is a
    // `Marked` mark over those bytes rather than a detected span —
    // a span it does not have is unspellable, not left absent. The
    // engine reverse-resolves the anchor, and the part rides along
    // inside it. The add names no part of its own: a container's
    // text belongs to the document.
    let Some(Edit::Add(add)) = edits.text.get(1) else {
        panic!("the second edit is the add");
    };
    assert_eq!(add.part, None, "text goes to the document itself");
    assert_eq!(
        add.location.range(),
        None,
        "a reviewer selection has no decoded range to report",
    );
    let sources = add.location.source_refs();
    let source = sources.first().expect("the add carries a source reference");
    assert_eq!(
        source.part.as_deref(),
        Some("word/document.xml"),
        "the part is carried by the source reference",
    );
    assert_eq!(
        source.range,
        200..215,
        "and so are the raw offsets, which are what the engine \
         reverse-resolves: without the range there is nothing to \
         resolve, so a deserializer dropping it must fail here",
    );

    // Validating needs the report the edits target — an id is only
    // meaningful against one — so a handler parses here and
    // validates once it has the audit.
}

#[test]
fn contradictions_are_caught_before_anything_is_applied() {
    // Two retags setting the same field are two answers to one
    // question. Disjoint fields merge, and a repeated suppress
    // dedupes, so this is the pair that has to be rejected.
    let (report, id) = report_with_one();
    let retag = |label: &str| {
        Edit::Retag(Retag {
            id,
            label: Some(LabelRef::new(label)),
            location: None,
            reason: None,
        })
    };
    let mut edits = EditSet::default();
    edits.text.push(retag("person_name"));
    edits.text.push(retag("email_address"));

    let err = edits
        .validate(&report)
        .expect_err("two labels for one entity contradict");
    assert!(err.to_string().contains(&id.to_string()), "{err}");
}

#[test]
fn apply_lands_add_retag_and_suppress_on_the_report() {
    let (mut report, id) = report_with_one();
    let mut edits = EditSet::default();

    edits.text.push(Edit::Add(Add {
        label: LabelRef::new("phone_number"),
        location: TextLocation::inline(10..22),
        part: None,
        reason: None,
    }));
    edits.text.push(Edit::Retag(Retag {
        id,
        label: Some(LabelRef::new("person_name")),
        location: None,
        reason: None,
    }));

    edits.apply(&mut report, REVIEWER).expect("composable");

    let entities = entities(&report);
    assert_eq!(entities.len(), 2, "the added entity is on the report");

    let retagged = entities.iter().find(|e| e.id() == id).expect("original");
    assert_eq!(retagged.label().as_str(), "person_name", "retag landed");

    let added = entities.iter().find(|e| e.id() != id).expect("added");
    assert!(
        added
            .audit()
            .events()
            .iter()
            .any(|e| matches!(e.kind, AuditKind::Included(_))),
        "an added entity carries human provenance",
    );

    // The caller keeps its edits either way; see
    // `applying_leaves_the_caller_s_edits_alone`.
    assert_eq!(edits.text.len(), 2, "the caller's edits are untouched");
}

#[test]
fn suppress_stamps_the_entity() {
    let (mut report, id) = report_with_one();

    let mut edits = EditSet::default();
    edits.text.push(Edit::Suppress(Suppress {
        id,
        reason: Some("fp".to_owned()),
    }));
    edits
        .apply(&mut report, REVIEWER)
        .expect("the edits apply to this report");

    let e = entities(&report).iter().find(|e| e.id() == id).unwrap();
    assert!(e.is_suppressed(), "suppression stamped on the trail");
}

#[test]
fn a_third_retag_conflicts_with_the_first() {
    // label, then location, then label again. The middle edit
    // merges with both neighbours, so comparing only against the
    // most recent would let two labels through and silently apply
    // the last.
    let (report, id) = report_with_one();
    let retag = |label: Option<&str>, location: Option<TextLocation>| {
        Edit::Retag(Retag {
            id,
            label: label.map(LabelRef::new),
            location,
            reason: None,
        })
    };

    let mut edits = EditSet::default();
    edits.text.push(retag(Some("a"), None));
    edits
        .text
        .push(retag(None, Some(TextLocation::inline(0..4))));
    edits.text.push(retag(Some("b"), None));

    let err = edits
        .validate(&report)
        .expect_err("two labels for one entity contradict, however they are interleaved");
    assert!(err.to_string().contains(&id.to_string()), "{err}");
}

#[test]
fn an_added_entity_keeps_its_reason_and_reviewer() {
    // The edit is consumed once applied, so if the trail does not
    // carry them the audit can no longer say who added the entity.
    let mut report = Report::new().insert_part::<Text>(document(), Vec::new());
    let mut edits = EditSet::default();
    edits.text.push(Edit::Add(Add {
        label: LabelRef::new("phone_number"),
        location: TextLocation::inline(10..22),
        part: None,
        reason: Some("recognizer missed it".to_owned()),
    }));
    edits
        .apply(&mut report, REVIEWER)
        .expect("the edits apply to this report");

    let added = &entities(&report)[0];
    let birth = &added.audit().events()[0];
    assert_eq!(
        birth.actor(),
        Some(Actor::Reviewer(REVIEWER)),
        "the reviewer who applied the edits is the one the birth names",
    );
    let AuditKind::Included(included) = &birth.kind else {
        panic!("an added entity is born of an inclusion");
    };
    let Some(Attribution::Freeform(freeform)) = &included.attribution else {
        panic!("the rationale rides on a freeform attribution");
    };
    assert_eq!(freeform.name.as_str(), "recognizer missed it");
}

#[test]
fn retagging_does_not_unsuppress() {
    // A retag records `ManualIntent::Relabel`, which `is_suppressed`
    // skips: a correction says nothing about whether the entity is
    // redacted, so it must not revive a suppressed one.
    let (mut report, id) = report_with_one();

    let mut edits = EditSet::default();
    edits
        .text
        .push(Edit::Suppress(Suppress { id, reason: None }));
    edits
        .apply(&mut report, REVIEWER)
        .expect("the edits apply to this report");

    let mut edits = EditSet::default();
    edits.text.push(Edit::Retag(Retag {
        id,
        label: Some(LabelRef::new("person_name")),
        location: None,
        reason: Some("wrong label".to_owned()),
    }));
    edits
        .apply(&mut report, REVIEWER)
        .expect("the edits apply to this report");

    let e = entities(&report).iter().find(|e| e.id() == id).unwrap();
    assert!(
        e.is_suppressed(),
        "a correction must not lift a suppression"
    );
    assert_eq!(
        e.label().as_str(),
        "person_name",
        "but the retag still applied"
    );
}

#[test]
fn applying_leaves_the_caller_s_edits_alone() {
    // `apply` takes `&self`: an edit set is the caller's own input,
    // not state this crate keeps. A server holds the set it parsed
    // from the request and can still report on it afterwards.
    let (mut report, id) = report_with_one();
    let mut edits = EditSet::default();
    edits
        .text
        .push(Edit::Suppress(Suppress { id, reason: None }));
    edits.text.push(Edit::Suppress(Suppress {
        // A second decision on the same channel that merges with
        // the first rather than contradicting it.
        id,
        reason: None,
    }));

    edits
        .apply(&mut report, REVIEWER)
        .expect("the edits apply to this report");

    assert_eq!(edits.text.len(), 2, "both edits survive the apply");
    let stamped = entities(&report)
        .iter()
        .find(|e| e.id() == id)
        .expect("the real entity")
        .is_suppressed();
    assert!(stamped, "the edit that found its target still applied");
}

#[test]
fn a_retag_records_who_corrected_it() {
    // `ManualIntent::Relabel` is what lets a correction carry the
    // reviewer's rationale onto the trail — the edit itself is
    // consumed once applied, so without this the audit could not
    // say who changed the entity.
    let (mut report, id) = report_with_one();
    let mut edits = EditSet::default();
    edits.text.push(Edit::Retag(Retag {
        id,
        label: Some(LabelRef::new("person_name")),
        location: None,
        reason: Some("recognizer mislabelled it".to_owned()),
    }));

    edits
        .apply(&mut report, REVIEWER)
        .expect("the edits apply to this report");

    let entity = &entities(&report)[0];
    let event = entity
        .audit()
        .events()
        .iter()
        .find(|e| {
            matches!(&e.kind, AuditKind::Manual(m) if matches!(m.intent, ManualIntent::Relabel { .. }))
        })
        .expect("a retag records a Relabel event");
    assert_eq!(
        event.actor(),
        Some(Actor::Reviewer(REVIEWER)),
        "the applying reviewer"
    );
    let AuditKind::Manual(manual) = &event.kind else {
        unreachable!("matched above")
    };
    let Some(Attribution::Freeform(freeform)) = &manual.attribution else {
        panic!("the rationale rides on a freeform attribution");
    };
    assert_eq!(freeform.name.as_str(), "recognizer mislabelled it");
}

#[test]
fn an_edit_naming_no_entity_in_the_report_is_rejected() {
    // `apply` skips a target it cannot find, without a word. A
    // reviewer would be told their suppression took effect while
    // the document still carries the entity, so the set has to be
    // rejected before it is applied.
    let (report, _) = report_with_one();
    let stale = Uuid::from_u128(999);

    let mut edits = EditSet::default();
    edits.edit(Edit::<Text>::Suppress(Suppress {
        id: stale,
        reason: None,
    }));

    let err = edits
        .validate(&report)
        .expect_err("a stale id is not applicable to this report");
    assert_eq!(err.entity_id(), Some(stale));
    assert!(
        matches!(err, EditError::UnknownTarget { .. }),
        "the reason is the missing target, not a contradiction: {err}",
    );
}

#[test]
fn an_edit_filed_under_the_wrong_modality_is_rejected() {
    // Each modality is applied in its own pass, so a text entity's
    // id in the image bucket finds nothing and vanishes silently.
    // The report is searched under the bucket's modality, so this
    // reads as an unknown target — which it is, for that modality.
    let (report, id) = report_with_one();

    let mut edits = EditSet::default();
    edits
        .image
        .push(Edit::Suppress(Suppress { id, reason: None }));

    let err = edits
        .validate(&report)
        .expect_err("a text entity is not an image entity");
    assert!(
        matches!(
            err,
            EditError::UnknownTarget {
                modality: "image",
                ..
            }
        ),
        "reported against the bucket it was filed under: {err}",
    );
}

#[test]
fn an_image_add_lands_in_the_part_it_names() {
    // The case this field exists for. A container's embedded media
    // is a report group of its own, so an image entity lives under
    // its part — a reviewer boxing a face in `image1.png` has
    // nowhere to put it otherwise.
    //
    // Text does not need this: a DOCX's `word/document.xml` text
    // belongs to the document part itself, and where a span came
    // from is carried by `TextLocation::source_refs`.
    let part = document().child("word/media/image1.png");
    let mut report = Report::new()
        .insert_part::<Text>(document(), Vec::new())
        .insert_part::<Image>(part.clone(), Vec::new());

    let mut edits = EditSet::default();
    edits.edit(Edit::Add(Add::<Image> {
        label: LabelRef::new("person_name"),
        location: ImageLocation::new(BoundingBox::new(Point::new(0.0, 0.0), Point::new(4.0, 4.0))),
        part: Some(vec![
            DOCUMENT.to_owned(),
            "word/media/image1.png".to_owned(),
        ]),
        reason: None,
    }));

    edits.apply(&mut report, REVIEWER).expect("the part exists");

    assert_eq!(
        report
            .parts()
            .get::<Image>(&part)
            .map(|part| part.entities())
            .expect("the part carries entities")
            .len(),
        1,
        "the addition landed in the part",
    );
}

#[test]
fn an_add_naming_an_absent_part_is_rejected() {
    // Landing drops an add whose part the report does not carry, so without this the addition would vanish and the
    // reviewer would be told it landed.
    let report = Report::new().insert_part::<Text>(document(), Vec::new());

    let mut edits = EditSet::default();
    edits.edit(Edit::Add(Add::<Text> {
        label: LabelRef::new("email_address"),
        location: TextLocation::inline(0..4),
        part: Some(vec![DOCUMENT.to_owned(), "word/nonexistent.xml".to_owned()]),
        reason: None,
    }));

    let err = edits
        .validate(&report)
        .expect_err("the part is not in this report");
    assert!(
        matches!(&err, EditError::UnknownPart { part, .. } if part.last().map(String::as_str) == Some("word/nonexistent.xml")),
        "the error names the missing part: {err}",
    );
    assert_eq!(err.entity_id(), None, "an add names no entity");
}

#[test]
fn an_add_naming_no_part_needs_its_medium_in_the_document() {
    // The sole document is text, so an image add with no part has
    // nowhere to go: rejected up front, not refused by elide later.
    let report = Report::new().insert_part::<Text>(document(), Vec::new());
    let mut edits = EditSet::default();
    edits.edit(Edit::Add(Add::<Image> {
        label: LabelRef::new("person_name"),
        location: ImageLocation::new(BoundingBox::new(Point::new(0.0, 0.0), Point::new(4.0, 4.0))),
        part: None,
        reason: None,
    }));
    let err = edits
        .validate(&report)
        .expect_err("the document holds no image");
    assert!(
        matches!(
            err,
            EditError::UnknownPart {
                modality: "image",
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn hidden_items_are_indexed_in_part_order() {
    // The report keeps its parts unordered; the index must not.
    let parts = ["b.xml", "a.xml", "c.xml", "a.xml/nested"];
    let mut report = Report::new();
    for part in parts {
        let id = PartId::from_segments(part.split('/').map(str::to_owned));
        report = report.insert_part::<Text>(id, Vec::new());
    }
    let ordered: Vec<String> = elide_runtime_review::sorted_part_ids(report.parts())
        .into_iter()
        .map(|id| id.segments().collect::<Vec<_>>().join("/"))
        .collect();
    assert_eq!(ordered, ["a.xml", "a.xml/nested", "b.xml", "c.xml"]);
}

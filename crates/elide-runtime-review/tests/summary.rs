//! [`ReportSummary`]: a report's entities without their trails.

use elide::PartId;
use elide::audit::detection::{Dropped, Fused};
use elide::audit::recognition::{Flagged, Pattern, PatternRule};
use elide::audit::{AuditEvent, AuditHash, AuditKindTag};
use elide::content::ContentKind;
use elide::entity::{Entity, LabelRef};
use elide::modality::image::Image;
use elide::modality::text::{Text, TextLocation};
use elide::primitive::{ComponentId, Confidence};
use elide::report::Report;
use elide_runtime_review::{
    Add, Edit, EditSet, EntitySummary, PartSummary, ReportSummary, Suppress,
};
use serde_json::Value;

/// A text entity `label` at `at`, found by the pattern recognizer `by`.
fn entity(label: &str, at: (usize, usize), by: &str) -> Entity<Text> {
    Entity::new(
        Confidence::MAX,
        Pattern::new(
            ComponentId::new(by, "1"),
            LabelRef::new(label),
            TextLocation::inline(at.0..at.1),
            PatternRule::default(),
        ),
    )
}

/// An email both `regex` and `dictionary` found, fused into one entity.
fn fused_email() -> Entity<Text> {
    let mut kept = entity("email_address", (0, 5), "regex");
    let absorbed = entity("email_address", (0, 5), "dictionary");
    kept.fuse(
        &[absorbed],
        Fused::new(ComponentId::new("fusion", "1"), TextLocation::inline(0..5)),
        Confidence::MAX,
    );
    kept
}

/// A phone number a confidence threshold rejected.
fn dropped_phone() -> Entity<Text> {
    let mut entity = entity("phone_number", (10, 22), "regex");
    entity.record(AuditEvent::new(
        Confidence::MAX,
        Dropped::rejected(ComponentId::new("threshold", "1")),
    ));
    entity
}

/// A comment's author the docx format flagged for review.
fn flagged_comment() -> Entity<Text> {
    Entity::new(
        Confidence::MAX,
        Flagged::new(
            ComponentId::new("docx", "1"),
            LabelRef::new("person_name"),
            TextLocation::inline(30..38),
            ContentKind::Comment,
        ),
    )
}

/// A document whose body holds `body`, and which embeds an image nothing was
/// found in.
fn report(body: Vec<Entity<Text>>) -> Report {
    Report::new(["report.docx"].digest())
        .insert_part::<Text>(PartId::root(), body)
        .insert_part::<Image>(PartId::leaf("word/media/image1.png"), Vec::new())
}

/// The summaries of the document body's entities.
fn body(summary: &ReportSummary) -> &[EntitySummary<Text>] {
    let Some(PartSummary::Text { id, entities, .. }) = summary.parts.first() else {
        panic!("the body is the first part, as text");
    };
    assert_eq!(*id, PartId::root());
    entities
}

#[test]
fn a_fused_entity_lists_every_origin_and_a_dropped_one_is_left_out() {
    let fused = fused_email();
    let summary =
        ReportSummary::of(&report(vec![fused.clone(), dropped_phone()])).expect("summarizes");

    let body = body(&summary);
    assert_eq!(body.len(), 1, "the dropped phone number is left out");
    let email = &body[0];
    assert_eq!(email.id, fused.id());
    assert_eq!(email.state.label().as_str(), "email_address");
    assert!(!email.suppressed);

    let recognizers: Vec<_> = email
        .origins
        .iter()
        .map(|origin| {
            assert_eq!(origin.kind, AuditKindTag::Pattern);
            origin
                .recognizer
                .as_ref()
                .expect("a recognizer")
                .name
                .as_str()
        })
        .collect();
    assert_eq!(
        recognizers,
        ["regex", "dictionary"],
        "one origin per recognition fused in, and nothing else on the trail"
    );
}

#[test]
fn a_part_with_no_entities_is_kept() {
    // The studio finds the document's own part by its path, so every
    // part stays even when nothing was found in it.
    let summary = ReportSummary::of(&report(vec![dropped_phone()])).expect("summarizes");

    assert_eq!(summary.parts.len(), 2);
    assert!(body(&summary).is_empty());
    let Some(PartSummary::Image { id, entities, .. }) = summary.parts.get(1) else {
        panic!("the embedded image is the second part");
    };
    assert_eq!(*id, PartId::leaf("word/media/image1.png"));
    assert!(entities.is_empty());
}

#[test]
fn a_reviewer_s_inclusion_and_suppression_are_shown() {
    let found = entity("person_name", (0, 5), "regex");
    let mut report = report(vec![found.clone()]);
    let mut edits = EditSet::default();
    edits.text.push(Edit::Add(Add {
        label: LabelRef::new("phone_number"),
        location: TextLocation::inline(10..22),
        part: Vec::new(),
        reason: None,
    }));
    edits.text.push(Edit::Suppress(Suppress {
        id: found.id(),
        reason: None,
    }));
    edits.apply(&mut report, "alice").expect("applies");

    let summary = ReportSummary::of(&report).expect("summarizes");
    let body = body(&summary);

    let suppressed = body.iter().find(|e| e.id == found.id()).expect("found");
    assert!(suppressed.suppressed);

    let added = body.iter().find(|e| e.id != found.id()).expect("added");
    let [included] = added.origins.as_slice() else {
        panic!("an added entity has one origin, the inclusion");
    };
    assert_eq!(included.kind, AuditKindTag::Included);
    assert_eq!(included.reviewer.as_deref(), Some("alice"));
    assert_eq!(included.label.as_str(), "phone_number");
    assert!(included.recognizer.is_none());
}

#[test]
fn a_flagged_entity_names_its_kind_and_a_detected_one_does_not() {
    let summary =
        ReportSummary::of(&report(vec![fused_email(), flagged_comment()])).expect("summarizes");
    let entities = body(&summary);
    assert_eq!(entities[0].kind, None);
    assert_eq!(entities[1].kind, Some(ContentKind::Comment));
    assert_eq!(entities[1].origins[0].kind, AuditKindTag::Flagged);

    let json = serde_json::to_value(&summary).expect("serializes");
    let json = &json["parts"][0]["entities"];
    assert!(json[0].get("kind").is_none(), "a detected entity has none");
    assert_eq!(json[1]["kind"], "comment");
}

#[test]
fn the_json_has_the_report_s_shape_without_trails() {
    let summary = ReportSummary::of(&report(vec![fused_email()])).expect("summarizes");
    let json = serde_json::to_value(&summary).expect("serializes");

    let part = &json["parts"][0];
    assert_eq!(part["modality"], "text");
    assert_eq!(part["id"], serde_json::json!([]));
    assert!(part.get("kind").is_none(), "the body's kind goes unsaid");
    let entity = &part["entities"][0];
    assert!(entity.get("audit").is_none(), "no trail");
    for field in [
        "id",
        "label",
        "location",
        "confidence",
        "suppressed",
        "origins",
    ] {
        assert!(entity.get(field).is_some(), "`{field}` is on the entity");
    }
    assert_eq!(json["parts"][1]["modality"], "image");
}

#[test]
fn the_schema_describes_every_field_the_json_carries() {
    // The entity's own fields come from elide's `EntityState`,
    // flattened: the schema must carry them beside the summary's own.
    let summary = ReportSummary::of(&report(vec![fused_email()])).expect("summarizes");
    let json = serde_json::to_value(&summary).expect("serializes");
    let schema = serde_json::to_value(schemars::schema_for!(ReportSummary)).expect("schema");

    let described = |name: &str| -> Vec<String> {
        let def = &schema["$defs"][name];
        let mut keys: Vec<String> = def["properties"]
            .as_object()
            .unwrap_or_else(|| panic!("`{name}` describes its properties: {def}"))
            .keys()
            .cloned()
            .collect();
        keys.sort();
        keys
    };

    let Value::Object(entity) = &json["parts"][0]["entities"][0] else {
        panic!("an entity is an object");
    };
    let entity_props = described("TextEntitySummary");
    for key in entity.keys() {
        assert!(
            entity_props.contains(key),
            "`{key}` is described: {entity_props:?}"
        );
    }

    let Value::Object(origin) = &json["parts"][0]["entities"][0]["origins"][0] else {
        panic!("an origin is an object");
    };
    let origin_props = described("EntityOrigin");
    for key in origin.keys() {
        assert!(origin_props.contains(key), "`{key}` is described");
    }
}

#[test]
fn every_modality_is_tagged_as_elide_names_it() {
    // The `modality` tag is the variant name; it has to be the same
    // string elide's own report writes for that part.
    use elide::modality::Modality;
    use elide::modality::audio::Audio;
    use elide::modality::tabular::Tabular;

    let schema = serde_json::to_value(schemars::schema_for!(PartSummary)).expect("schema");
    let tags: Vec<&str> = schema["oneOf"]
        .as_array()
        .expect("one schema per modality")
        .iter()
        .map(|variant| {
            variant["properties"]["modality"]["const"]
                .as_str()
                .unwrap_or_else(|| panic!("a constant tag: {variant}"))
        })
        .collect();

    assert_eq!(tags, [Text::NAME, Tabular::NAME, Image::NAME, Audio::NAME]);
}

//! End-to-end export tests over a small plaintext sample.
//!
//! Analyze `sample.txt`, write the pending report as JSON (read back through
//! `Schema::read`) and as each CSV table, assert the output has the shape the
//! module docs promise, and drop the exports as `sample.pending.{json,...}`
//! artefacts under `tests/testdata/` for humans to inspect. Reviewer-override
//! paths are exercised by suppressing one detected entity before the CSV export
//! runs.

mod support;

use std::io::Cursor;

use elide::ErrorKind;
use elide::modality::image::Image;
use elide::modality::text::Text;
use elide::schema::Schema;
use elide_runtime::PendingReport;
use elide_runtime::export::{ExportCsv, Table};
use elide_runtime_governance::policy::Policy;
use schemars::SchemaGenerator;
use support::{
    REVIEWER, RootPart, engine, expect_err, redact, removing, sample, scoped, zip_entry,
};

use self::support::write_artefact;

/// Detect the sample's contact labels without redacting them: a request names
/// the labels to find, and these tests exercise the export writers over what
/// detection produced.
fn detect_only() -> Policy {
    scoped(
        "detect-contacts",
        "contact",
        &["email_address", "phone_number"],
    )
}

async fn analyze() -> PendingReport {
    support::analyze(&engine(), sample(), &[detect_only()]).await
}

/// The body's text entity ids, in the order the recognizer emitted them.
/// Decisions key by id, so this is what a caller indexes.
fn text_entity_ids(pending: &PendingReport) -> Vec<uuid::Uuid> {
    pending
        .report
        .text_entities()
        .iter()
        .map(|entity| entity.id())
        .collect()
}

/// Suppress the first detected entity as a reviewer would, so the review-export
/// path has something to emit.
///
/// The edits are *applied*: an `EditSet` on its own leaves no trace on the
/// report, and it is the `Manual` event `apply` stamps that the reviews table
/// projects. Before this applied them, the two tests below asserted over a
/// pending report no reviewer had touched.
fn suppress_first_as_reviewer(pending: &mut PendingReport, reason: Option<&str>) -> uuid::Uuid {
    let ids = text_entity_ids(pending);
    assert!(!ids.is_empty(), "sample fixture must produce entities");
    support::suppress(pending, ids[0], reason);
    ids[0]
}

#[tokio::test]
async fn json_round_trips_through_schema_read_and_drops_artefact() {
    let pending = analyze().await;
    let buf = serde_json::to_vec_pretty(&pending).expect("serializes");
    write_artefact("sample", "pending.json", &buf);

    // `PendingReport` is Serialize-only: it reads back through `Schema::read`,
    // against the digest it had when written.
    let mut de = serde_json::Deserializer::from_slice(&buf);
    let round = Schema::builtin()
        .read::<PendingReport, _>(&pending.digest(), &mut de)
        .expect("round-trip deserialize");
    let original = pending.report.text_entities();
    let round = round.report.text_entities();
    assert_eq!(
        original.len(),
        round.len(),
        "round-trip must preserve entity count",
    );
    assert_eq!(
        original[0].id(),
        round[0].id(),
        "round-trip must preserve entity ids",
    );
}

/// A pending report reads back under the registry a host reads everything else
/// with, not only elide's built-in one: one that reads its report's modality
/// takes it, one that does not refuses it rather than dropping its entities,
/// and the schema describes the same.
#[tokio::test]
async fn a_pending_report_reads_back_under_the_hosts_registry() {
    let pending = analyze().await;
    let json = serde_json::to_string(&pending).expect("a pending report serializes");

    let text = Schema::new().with_modality::<Text>();
    let mut de = serde_json::Deserializer::from_str(&json);
    text.read::<PendingReport, _>(&pending.digest(), &mut de)
        .expect("a registry reading text reads a pending report holding text");

    let image = Schema::new().with_modality::<Image>();
    let mut de = serde_json::Deserializer::from_str(&json);
    let err = expect_err!(
        image.read::<PendingReport, _>(&pending.digest(), &mut de),
        "a registry without text must not read a pending report holding text"
    );
    assert_eq!(err.kind(), ErrorKind::MalformedInput, "{err}");

    let schema = text.json_schema::<PendingReport>(&mut SchemaGenerator::default());
    let mapping = &schema.as_value()["properties"]["report"]["properties"]["parts"]["items"]["discriminator"]
        ["mapping"];
    let modalities: Vec<_> = mapping.as_object().expect("a mapping").keys().collect();
    assert_eq!(
        modalities,
        ["text"],
        "the schema describes the registry's modalities"
    );

    // The rest is the struct's own derived schema: its fields'
    // docs, which of them are required, and no field besides.
    let schema = schema.as_value();
    assert!(
        schema["properties"]["source"]["description"].is_string(),
        "fields carry their docs: {schema}"
    );
    assert!(
        schema["properties"]["report"]["description"].is_string(),
        "the registry's report keeps the field's description: {schema}"
    );
    assert_eq!(schema["additionalProperties"], false, "{schema}");
    let required = schema["required"].as_array().expect("required fields");
    assert!(!required.contains(&"recognition".into()), "{schema}");
    assert!(required.contains(&"report".into()), "{schema}");
}

#[tokio::test]
async fn write_entities_csv_has_header_and_one_row_per_entity() {
    let pending = analyze().await;
    let mut buf = Vec::new();
    pending
        .write_csv(Table::Entities, &mut buf)
        .expect("entities table exports");
    write_artefact("sample", "pending-entities.csv", &buf);
    let output = String::from_utf8(buf).expect("csv is utf-8");

    let mut lines = output.lines();
    let header = lines.next().expect("header line present");
    assert_eq!(
        header, "part_id,modality,entity_id,label,confidence,coref",
        "column order matches the row struct",
    );

    let row_count = lines.count();
    let entities = pending.report.text_entities();
    assert_eq!(
        row_count,
        entities.len(),
        "one row per entity: the fixture is one document with no \
         nested parts, and the sole-document shorthand must not \
         double-count it against the part tree",
    );
}

#[tokio::test]
async fn write_provenance_csv_emits_one_row_per_event() {
    let pending = analyze().await;
    let mut buf = Vec::new();
    pending
        .write_csv(Table::Trail, &mut buf)
        .expect("trail table exports");
    write_artefact("sample", "pending-trail.csv", &buf);
    let output = String::from_utf8(buf).expect("csv is utf-8");

    let mut lines = output.lines();
    let header = lines.next().expect("header line present");
    assert_eq!(
        header,
        "entity_id,event_index,kind,actor,actor_version,confidence,timestamp,payload_id",
    );

    let row_count = lines.count();
    let entities = pending.report.text_entities();
    let expected_events: usize = entities
        .iter()
        .map(|entity| entity.audit().events().len())
        .sum();
    assert_eq!(
        row_count, expected_events,
        "one row per event across the whole pending report",
    );
}

/// Anonymize consumes the pending report and hands back the applied report, so
/// what was redacted exports from [`AnonymizedDocument`], in the same tables:
/// each entity's trail now ends in its redaction.
///
/// [`AnonymizedDocument`]: elide_runtime::AnonymizedDocument
#[tokio::test]
async fn an_anonymized_document_exports_its_redactions() {
    let anonymized = redact(&engine(), sample(), &[removing(detect_only())], REVIEWER).await;

    let mut buf = Vec::new();
    anonymized
        .write_csv(Table::Trail, &mut buf)
        .expect("trail table exports");
    write_artefact("sample", "anonymized-trail.csv", &buf);
    let output = String::from_utf8(buf).expect("csv is utf-8");

    let redacted = output
        .lines()
        .filter(|line| line.split(',').nth(2) == Some("redacted"))
        .count();
    // Entities detection dropped stay in the report, unredacted.
    let removed = anonymized
        .report
        .text_entities()
        .iter()
        .filter(|entity| entity.audit().redaction().is_some())
        .count();
    assert!(removed > 0, "the sample has contacts to redact");
    assert_eq!(
        redacted, removed,
        "one redaction row per entity the fallback removed:\n{output}",
    );
}

#[tokio::test]
async fn export_csv_writes_every_table_by_iterating_tables() {
    // What the trait buys over three inherent methods: a caller
    // exports the whole pending report without naming each table, and gains
    // any table added later for free.
    let mut pending = analyze().await;
    suppress_first_as_reviewer(&mut pending, None);

    for table in <PendingReport as ExportCsv>::TABLES {
        let mut buf = Vec::new();
        pending
            .write_csv(*table, &mut buf)
            .unwrap_or_else(|err| panic!("{table} table exports: {err}"));
        let output = String::from_utf8(buf).expect("csv is utf-8");
        let header = output.lines().next().expect("header line present");
        assert!(
            header.contains(Table::JOIN_KEY),
            "every table carries the join key so they recombine; \
             {table} header was {header:?}",
        );
    }
}

#[tokio::test]
async fn export_csv_bundles_every_table_into_one_zip() {
    let mut pending = analyze().await;
    suppress_first_as_reviewer(&mut pending, None);

    let archive = pending
        .to_zip()
        .expect("the pending report bundles into a zip");
    write_artefact("sample", "pending-tables.zip", &archive);

    let zip = zip::ZipArchive::new(Cursor::new(&archive)).expect("archive opens");
    // zip 9 yields `Result<Cow<str>>` per entry rather than `&str`:
    // a name can be invalid UTF-8, which it now reports instead of
    // hiding.
    let names: Vec<String> = zip
        .file_names()
        .map(|name| {
            name.expect("fixture entry names are valid UTF-8")
                .into_owned()
        })
        .collect();
    for table in <PendingReport as ExportCsv>::TABLES {
        assert!(
            names.contains(&format!("{table}.csv")),
            "the archive carries one entry per table; got {names:?}",
        );
    }

    // Entries are real CSV, not empty placeholders.
    let csv = String::from_utf8(zip_entry(&archive, "entities.csv")).expect("entry is utf-8");
    assert!(
        csv.lines()
            .next()
            .is_some_and(|h| h.contains(Table::JOIN_KEY)),
        "the archived table keeps its header; got {csv:?}",
    );
}

#[tokio::test]
async fn write_reviews_csv_emits_one_row_per_override_with_its_reason() {
    let mut pending = analyze().await;
    let suppressed =
        suppress_first_as_reviewer(&mut pending, Some("false positive: a sample name"));

    let mut buf = Vec::new();
    pending
        .write_csv(Table::Reviews, &mut buf)
        .expect("reviews table exports");
    write_artefact("sample", "pending-reviews.csv", &buf);
    let output = String::from_utf8(buf).expect("csv is utf-8");

    let mut lines = output.lines();
    assert_eq!(
        lines.next().expect("header line present"),
        "entity_id,intent,reviewer,authority,reason,timestamp",
    );

    let rows: Vec<&str> = lines.collect();
    assert_eq!(rows.len(), 1, "one override was made; got {rows:?}");
    let row = rows[0];

    assert!(
        row.contains(&suppressed.to_string()),
        "the row must name the entity overridden, so it joins the other tables: {row}",
    );
    assert!(
        row.contains("suppress"),
        "and which decision was made: {row}",
    );
    assert!(
        row.contains("false positive: a sample name"),
        "and the reviewer's reason, which is the whole point of this table — \
         the trail table renders the intent but has no column for it: {row}",
    );
    assert!(row.contains(REVIEWER), "and who made it: {row}",);
}

#[tokio::test]
async fn an_unreviewed_pending_report_exports_an_empty_reviews_table() {
    // An export runs whether or not a review happened. A header
    // with no rows says "nothing was overridden"; failing would
    // make the common case look like an error.
    let pending = analyze().await;

    let mut buf = Vec::new();
    pending
        .write_csv(Table::Reviews, &mut buf)
        .expect("the table exports even with no overrides");
    let output = String::from_utf8(buf).expect("csv is utf-8");

    assert_eq!(
        output.lines().count(),
        1,
        "header only, no rows: {output:?}",
    );
}

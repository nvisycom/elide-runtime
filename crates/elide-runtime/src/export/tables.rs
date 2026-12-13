//! CSV export for a [`PendingReport`] and an [`AnonymizedDocument`]: what
//! analysis found, and what anonymize redacted. Gated on the `export-csv` cargo
//! feature.
//!
//! Three tables, one join key, via [`ExportCsv`]. Each writes to any
//! `impl Write`; callers decide where the bytes land (a file, an HTTP body, an
//! S3 upload):
//!
//! - [`Table::Entities`]: one row per detected entity. Scalar essentials only.
//! - [`Table::Trail`]: one row per event on every entity's trail chain.
//! - [`Table::Reviews`]: one row per reviewer override, with the rationale the
//!   trail table has no column for.
//!
//! All three join on `entity_id`. The design choice for CSV is honest scalar
//! columns everywhere: no JSON blobs, no polymorphic locations. Callers that
//! need location details or nested payloads serialize the value as JSON.

use std::{io, result};

use elide::audit::review::ManualIntent;
use elide::audit::{Actor, AuditEventView, AuditKindTag};
use elide::redaction::Attribution;
use elide::report::Parts;
use elide::{PartId, Result};
use serde::{Serialize, Serializer};
use uuid::Uuid;

use super::{ExportCsv, Table, write_rows};
use crate::{AnonymizedDocument, PendingReport};

impl ExportCsv for PendingReport {
    /// Entities first, then their trail, then reviewer decisions: each table
    /// joins onto the first one's `entity_id`, so this is the order a reader
    /// builds them up in.
    const TABLES: &'static [Table] = &[Table::Entities, Table::Trail, Table::Reviews];

    /// Write one table of this pending report as CSV.
    ///
    /// | table | columns |
    /// |---|---|
    /// | [`Entities`] | `part_id, modality, entity_id, label, confidence, coref` |
    /// | [`Trail`] | `entity_id, event_index, kind, actor, actor_version, confidence, timestamp, payload_id` |
    /// | [`Reviews`] | `entity_id, intent, reviewer, authority, reason, timestamp` |
    ///
    /// All three carry `entity_id` so they join back together.
    ///
    /// [`Reviews`] is a projection of the manual events already on the report,
    /// not of the [`EditSet`] a caller applied: once applied, an override *is*
    /// part of a detection's trail. It exists beside [`Trail`] because that
    /// table renders every kind with one identifier column, which has nowhere
    /// to put a reviewer's rationale.
    ///
    /// Rows are sorted for stable diffs: entities by `(part_id, entity_id)`,
    /// trail by `(entity_id, event_index)`, reviews by
    /// `(entity_id, timestamp)`.
    ///
    /// `part_id` is the part's path within the document as a JSON array, `[]`
    /// for the document's own content, and `coref` is empty outside a
    /// coreference cluster.
    ///
    /// Locations and nested event payloads are dropped: CSV holds neither
    /// polymorphic locations nor event chains. Callers who need them serialize
    /// the value as JSON.
    ///
    /// # Errors
    ///
    /// Returns [`Processing`] on I/O or serialization failure.
    ///
    /// [`EditSet`]: elide_runtime_review::EditSet
    /// [`Entities`]: Table::Entities
    /// [`Trail`]: Table::Trail
    /// [`Reviews`]: Table::Reviews
    /// [`Processing`]: elide::ErrorKind::Processing
    fn write_csv<W: io::Write>(&self, table: Table, writer: W) -> Result<()> {
        write_table(self.report.parts(), table, writer)
    }
}

impl ExportCsv for AnonymizedDocument {
    /// The same tables as a [`PendingReport`]'s, read from the applied report:
    /// each entity's trail now ends in the redaction that ran on it.
    const TABLES: &'static [Table] = <PendingReport as ExportCsv>::TABLES;

    /// Write one table of what this anonymize redacted as CSV, in the columns
    /// and order [`PendingReport`]'s export documents.
    ///
    /// # Errors
    ///
    /// Returns [`Processing`] on I/O or serialization failure.
    ///
    /// [`Processing`]: elide::ErrorKind::Processing
    fn write_csv<W: io::Write>(&self, table: Table, writer: W) -> Result<()> {
        write_table(self.report.parts(), table, writer)
    }
}

/// Write `table` of the report `parts` reads.
fn write_table<W: io::Write>(parts: Parts<'_>, table: Table, writer: W) -> Result<()> {
    match table {
        Table::Entities => write_rows(writer, EntityRow::header(), entity_rows(parts)),
        Table::Trail => write_rows(writer, TrailRow::header(), trail_rows(parts)),
        Table::Reviews => write_rows(writer, ReviewRow::header(), review_rows(parts)),
    }
}

/// Every entity across every part, sorted by `(part_id, entity_id)` for stable
/// output.
fn entity_rows(parts: Parts<'_>) -> Vec<EntityRow<'_>> {
    let mut rows: Vec<_> = parts
        .entities()
        .map(|found| {
            let entity = found.entity();
            EntityRow {
                part_id: encode_part_path(found.part()),
                modality: found.modality(),
                entity_id: entity.id(),
                label: entity.label().as_str(),
                confidence: f32::from(entity.confidence()),
                coref: entity.coref().map(|c| c.as_str()),
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        a.part_id
            .cmp(&b.part_id)
            .then(a.entity_id.cmp(&b.entity_id))
    });
    rows
}

/// One row per event on every entity's trail, sorted by
/// `(entity_id, event_index)`.
fn trail_rows(parts: Parts<'_>) -> Vec<TrailRow<'_>> {
    let mut rows = Vec::new();
    for entity in parts.entities().map(|found| found.entity()) {
        for (index, event) in entity.events().enumerate() {
            let (actor, actor_version) = match event.actor() {
                Some(Actor::Component(component)) => (
                    Some(component.name.as_str()),
                    Some(component.version.as_str()),
                ),
                Some(Actor::Reviewer(reviewer)) => (Some(reviewer), None),
                None => (None, None),
            };
            rows.push(TrailRow {
                entity_id: entity.id(),
                event_index: index,
                kind: event.tag(),
                actor,
                actor_version,
                confidence: f32::from(event.confidence()),
                timestamp: event.timestamp().to_string(),
                payload_id: payload_id(&event),
            });
        }
    }
    rows.sort_by(|a, b| {
        a.entity_id
            .cmp(&b.entity_id)
            .then(a.event_index.cmp(&b.event_index))
    });
    rows
}

/// One row per reviewer decision, sorted by `(entity_id, timestamp)`.
///
/// Walks the same trails the [`Trail`] table does and keeps only a reviewer's
/// inclusion and manual events, so an entity no reviewer touched contributes
/// nothing and an entity overridden twice contributes two rows.
///
/// Empty for a report no reviewer touched, which is the common case: an export
/// runs whether or not a review happened, and an empty table says "nothing was
/// overridden" rather than failing.
///
/// [`Trail`]: Table::Trail
fn review_rows(parts: Parts<'_>) -> Vec<ReviewRow<'_>> {
    let mut rows = Vec::new();
    for entity in parts.entities().map(|found| found.entity()) {
        for event in entity.events() {
            let intent = match (event.tag(), event.intent()) {
                (AuditKindTag::Included, _) => "include",
                (AuditKindTag::Manual, Some(intent)) => intent_name(intent),
                _ => continue,
            };
            let Some(reviewer) = event.reviewer() else {
                continue;
            };
            let (authority, reason) = match event.attribution() {
                Some(Attribution::Cited(cited)) => {
                    (Some(cited.authority.as_str()), cited.rationale.as_deref())
                }
                // A freeform attribution's `name` is where
                // `EditSet::apply` puts the reviewer's reason, so it
                // reads as the rationale rather than an authority.
                Some(Attribution::Freeform(freeform)) => (None, Some(freeform.name.as_str())),
                None => (None, None),
            };
            rows.push(ReviewRow {
                entity_id: entity.id(),
                intent,
                reviewer,
                authority,
                reason,
                timestamp: event.timestamp().to_string(),
            });
        }
    }
    // By timestamp within an entity, so two overrides on one
    // entity read in the order a reviewer made them.
    rows.sort_by(|a, b| {
        a.entity_id
            .cmp(&b.entity_id)
            .then_with(|| a.timestamp.cmp(&b.timestamp))
    });
    rows
}

/// One entity row for CSV export. Every borrowed field points into the source
/// report for the lifetime of the export.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
struct EntityRow<'a> {
    part_id: String,
    modality: &'a str,
    entity_id: Uuid,
    label: &'a str,
    #[serde(serialize_with = "serialize_confidence")]
    confidence: f32,
    coref: Option<&'a str>,
}

/// One trail row.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
struct TrailRow<'a> {
    entity_id: Uuid,
    event_index: usize,
    /// The event kind, in elide's own spelling.
    kind: AuditKindTag,
    /// Who acted: the component's name, or the reviewer's id. Empty for a kind
    /// that records a fact rather than an act.
    actor: Option<&'a str>,
    /// The component's version when it ran. Empty for a reviewer, who has none.
    actor_version: Option<&'a str>,
    #[serde(serialize_with = "serialize_confidence")]
    confidence: f32,
    timestamp: String,
    payload_id: Option<&'a str>,
}

/// One reviewer override: which decision a human made on an entity, and why.
///
/// Distinct from the [`Trail`] row for the same event, which renders the intent
/// but drops the rationale: CSV has no column for an `Attribution`, so trail
/// keeps the one identifier every kind carries and this table unpacks the one
/// kind that carries more.
///
/// [`Trail`]: Table::Trail
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
struct ReviewRow<'a> {
    entity_id: Uuid,
    /// `flag`, `suppress` or `amend`.
    intent: &'static str,
    /// Who made the decision, as the event names them.
    reviewer: &'a str,
    /// The cited authority, when the reviewer cited one. Empty for a freeform
    /// rationale and for an unexplained override.
    authority: Option<&'a str>,
    /// The reviewer's rationale: the citation's own rationale when cited, the
    /// policy label when freeform. Empty when the override carried no reason.
    reason: Option<&'a str>,
    timestamp: String,
}

/// The column spelling for one reviewer decision.
///
/// Shared with [`payload_id`], so the `payload_id` a trail row shows for a
/// manual event and the `intent` the reviews table shows cannot disagree.
const fn intent_name(intent: &ManualIntent) -> &'static str {
    match intent {
        ManualIntent::Suppress => "suppress",
        ManualIntent::Confirm => "confirm",
        ManualIntent::Relabel { .. } => "relabel",
        ManualIntent::Relocate => "relocate",
    }
}

impl EntityRow<'_> {
    const fn header() -> &'static [&'static str] {
        &[
            "part_id",
            "modality",
            "entity_id",
            "label",
            "confidence",
            "coref",
        ]
    }
}

impl TrailRow<'_> {
    const fn header() -> &'static [&'static str] {
        &[
            "entity_id",
            "event_index",
            "kind",
            "actor",
            "actor_version",
            "confidence",
            "timestamp",
            "payload_id",
        ]
    }
}

impl ReviewRow<'_> {
    const fn header() -> &'static [&'static str] {
        &[
            "entity_id",
            "intent",
            "reviewer",
            "authority",
            "reason",
            "timestamp",
        ]
    }
}

/// The one name an event carries beyond its actor, as the `payload_id` column:
/// the pattern rule, the model, the flagged or included label, a manual event's
/// intent.
///
/// `None` for the kinds whose actor is the whole story (a fusion's strategy, a
/// reconciler, a layer, an operator, each the row's `actor`), and for those
/// that carry no such name.
fn payload_id<'a>(event: &AuditEventView<'a>) -> Option<&'a str> {
    match event.tag() {
        AuditKindTag::Pattern | AuditKindTag::Model => event.matched_by(),
        AuditKindTag::Flagged | AuditKindTag::Included => event.label().map(|l| l.as_str()),
        // The reviewer is the row's `actor`; what distinguishes one
        // manual event from another is which decision it recorded.
        AuditKindTag::Manual => event.intent().map(intent_name),
        _ => None,
    }
}

/// Format a `f32` confidence with three decimal places.
fn serialize_confidence<S: Serializer>(value: &f32, s: S) -> result::Result<S::Ok, S::Error> {
    s.serialize_str(&format!("{value:.3}"))
}

/// One part path as a CSV cell: its segments as a JSON array.
///
/// Not [`PartId`]'s `Display`, which joins on `\u{203a}` and is documented
/// upstream as "a display convenience for error messages and logs, never parsed
/// back". A CSV is machine-read, and a segment may itself contain any
/// delimiter, so the cell carries the same segment array the wire form uses and
/// a consumer parses it back rather than splitting on a separator that may
/// change.
fn encode_part_path(id: &PartId) -> String {
    let segments: Vec<&str> = id.segments().collect();
    serde_json::to_string(&segments).unwrap_or_else(|_| id.to_string())
}

//! [`ReportSummary`]: a report's entities without their trails, as a review
//! screen reads them.
//!
//! A report carries every entity's trail, and most of its bulk is the trails of
//! entities detection dropped. A review screen needs none of that: what each
//! entity says, whether a reviewer suppressed it, and where it came from. This
//! is that summary, shaped like the report itself
//! (`{ parts: [{ id, modality, kind?, entities }] }`), so a reader of one reads
//! the other.
//!
//! Each entity's fields are elide's own [`EntityState`], flattened, so the
//! summary carries whatever elide records about an entity, under the same names
//! and schema, without restating it.

use elide::audit::{Actor, AuditEventView, AuditKindTag};
use elide::content::ContentKind;
use elide::entity::{Entity, EntityState, LabelRef};
use elide::modality::Modality;
use elide::modality::audio::Audio;
use elide::modality::image::Image;
use elide::modality::tabular::Tabular;
use elide::modality::text::Text;
use elide::primitive::{ComponentId, Confidence};
use elide::report::{Parts, Report};
use elide::{Error, PartId, Result};
use schemars::JsonSchema;
use serde::Serialize;
use uuid::Uuid;

/// A report's entities without their trails: what each says, whether a reviewer
/// suppressed it, and where it came from.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(
    description = "A report's entities without their trails: what each says, whether a \
    reviewer suppressed it, and where it came from. Shaped like the report: its parts in \
    path order, each with its entities. Entities detection dropped are left out."
)]
pub struct ReportSummary {
    /// Every part of the report, in path order, each with its entities.
    ///
    /// A part left with none is kept, so the document's own part is always
    /// there to find.
    pub parts: Vec<PartSummary>,
}

impl ReportSummary {
    /// The summary of `report`, leaving out the entities detection dropped.
    ///
    /// # Errors
    ///
    /// Returns [`MalformedInput`] for a part of a modality the runtime does not
    /// handle, which only a report built outside it can hold: summarizing the
    /// rest would hide that part's findings from the reviewer.
    ///
    /// [`MalformedInput`]: elide::ErrorKind::MalformedInput
    pub fn of(report: &Report) -> Result<Self> {
        let parts = report.parts();
        let parts = parts
            .ids()
            .map(|(id, modality)| PartSummary::of(parts, id, modality))
            .collect::<Result<_>>()?;
        Ok(Self { parts })
    }
}

/// One part of a report and its entities, tagged by the modality they were
/// decoded as.
///
/// Each part's `id` is its path within the document, empty for the document's
/// own content, its `kind` what content it is, left out for the body, and its
/// `entities` are in the part's order.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(tag = "modality", rename_all = "snake_case")]
pub enum PartSummary {
    /// A text part: the document body, or a text part it embeds.
    Text {
        /// The part's path within the document.
        id: PartId,
        /// What content the part is. Absent for the body.
        #[serde(skip_serializing_if = "is_body")]
        kind: ContentKind,
        /// The part's entities.
        entities: Vec<EntitySummary<Text>>,
    },
    /// A tabular part: a spreadsheet or a CSV.
    Tabular {
        /// The part's path within the document.
        id: PartId,
        /// What content the part is. Absent for the body.
        #[serde(skip_serializing_if = "is_body")]
        kind: ContentKind,
        /// The part's entities.
        entities: Vec<EntitySummary<Tabular>>,
    },
    /// An image part.
    Image {
        /// The part's path within the document.
        id: PartId,
        /// What content the part is. Absent for the body.
        #[serde(skip_serializing_if = "is_body")]
        kind: ContentKind,
        /// The part's entities.
        entities: Vec<EntitySummary<Image>>,
    },
    /// An audio part.
    Audio {
        /// The part's path within the document.
        id: PartId,
        /// What content the part is. Absent for the body.
        #[serde(skip_serializing_if = "is_body")]
        kind: ContentKind,
        /// The part's entities.
        entities: Vec<EntitySummary<Audio>>,
    },
}

impl PartSummary {
    /// The part `id` of `parts`, decoded as `modality`.
    fn of(parts: Parts<'_>, id: &PartId, modality: &str) -> Result<Self> {
        let kind = parts.kind(id).unwrap_or(ContentKind::Body);
        let id = id.clone();
        Ok(match modality {
            Text::NAME => Self::Text {
                entities: summarize(parts, &id)?,
                kind,
                id,
            },
            Tabular::NAME => Self::Tabular {
                entities: summarize(parts, &id)?,
                kind,
                id,
            },
            Image::NAME => Self::Image {
                entities: summarize(parts, &id)?,
                kind,
                id,
            },
            Audio::NAME => Self::Audio {
                entities: summarize(parts, &id)?,
                kind,
                id,
            },
            other => {
                return Err(Error::malformed(format!(
                    "a part holds `{other}` entities, a modality the summary does not cover"
                )));
            }
        })
    }
}

/// Whether `kind` is the body, which a part leaves unsaid, as the report
/// does.
fn is_body(kind: &ContentKind) -> bool {
    *kind == ContentKind::Body
}

/// The summaries of the entities of the part `id`, which holds `M`, leaving out
/// those detection dropped.
fn summarize<M: Modality>(parts: Parts<'_>, id: &PartId) -> Result<Vec<EntitySummary<M>>> {
    Ok(parts
        .get::<M>(id)?
        .entities()
        .iter()
        .filter(|entity| !entity.is_dropped())
        .map(EntitySummary::of)
        .collect())
}

/// One entity without its trail.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(bound(serialize = "EntityState<M>: Serialize"))]
#[schemars(
    bound = "M: JsonSchema, M::Location: JsonSchema",
    rename = "{M}EntitySummary"
)]
pub struct EntitySummary<M: Modality> {
    /// The entity's id, which a reviewer's edits name it by.
    pub id: Uuid,
    /// What the entity says: its label, location, confidence, and the rest
    /// elide reads from its trail, under elide's own names.
    #[serde(flatten)]
    pub state: EntityState<M>,
    /// The kind of hidden content it is, such as `comment` or `revision`,
    /// when its format flagged it. Absent for an entity detection found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ContentKind>,
    /// Whether a reviewer suppressed it, so redaction leaves it alone.
    pub suppressed: bool,
    /// Where it came from, in the order recorded: one for each origin fused
    /// into it.
    pub origins: Vec<EntityOrigin>,
}

impl<M: Modality> EntitySummary<M> {
    fn of(entity: &Entity<M>) -> Self {
        Self {
            id: entity.id(),
            state: entity.state().clone(),
            kind: entity.content_kind(),
            suppressed: entity.is_suppressed(),
            origins: entity
                .view()
                .detections()
                .filter_map(EntityOrigin::of)
                .collect(),
        }
    }
}

/// One origin of an entity: a pattern or model recognition, a flagged item of
/// hidden content, or a reviewer's inclusion.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct EntityOrigin {
    /// What it was: `pattern`, `model`, `flagged`, or `included`.
    pub kind: AuditKindTag,
    /// The label it was found as.
    pub label: LabelRef,
    /// How confident it was.
    pub confidence: Confidence,
    /// The recognizer or format that found it. Absent for a reviewer's
    /// inclusion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recognizer: Option<ComponentId>,
    /// The pattern or model that matched, when the recognizer named one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched_by: Option<String>,
    /// The reviewer who included it. Present only for an inclusion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<String>,
}

impl EntityOrigin {
    /// The origin `event` records, or `None` for an event that is not one.
    fn of(event: AuditEventView<'_>) -> Option<Self> {
        if !event.tag().is_detection() {
            return None;
        }
        let (recognizer, reviewer) = match event.actor() {
            Some(Actor::Component(component)) => (Some(component.clone()), None),
            Some(Actor::Reviewer(reviewer)) => (None, Some(reviewer.to_owned())),
            None => (None, None),
        };
        Some(Self {
            kind: event.tag(),
            label: event.label()?.clone(),
            confidence: event.confidence(),
            recognizer,
            matched_by: event.matched_by().map(str::to_owned),
            reviewer,
        })
    }
}

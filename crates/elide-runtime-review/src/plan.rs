//! [`HiddenContentPlan`]: which flagged hidden content a pass removes.
//!
//! Decode makes every segment of a class the hidden-content policy flags an
//! entity: a property, a comment, a tracked change. Each one is then either
//! removed or kept, never masked or replaced. An item is removed when:
//!
//! - **a reviewer removed it**: its latest verdict is a `Confirm`, which is
//!   what a reviewer's remove, and remove-all, record;
//! - **its label is sensitive**: the request's catalog declares the label the
//!   format gave it (an EXIF position is a location, a document's `creator` a
//!   person);
//! - **its value is sensitive**: a live finding, a recognizer's or a
//!   reviewer's, lies inside it or across its edge, an address in a description
//!   or a name in a comment.
//!
//! Everything else is kept, and so is an item a reviewer chose to keep: its
//! latest verdict is a `Suppress`. The item's own trail decides, so when
//! reviews disagree over time the latest one wins.
//!
//! A reviewer's keep suppresses everything within the item at the time, which
//! elide's redaction pass skips. A span a reviewer adds inside a kept item
//! afterwards is its own decision: it is redacted like any finding, and the
//! rest of the item is kept. Removing the whole item takes a remove on the item
//! itself. A removed item's `Remove` covers whatever lies inside it.
//!
//! Worked out over the whole report rather than per entity because a value's
//! sensitivity is about two entities at once: a finding and the item containing
//! it. A rule only ever sees one.
//!
//! The plan only decides: [`removed`] is the set of flagged items that go. The
//! provider's anonymizers turn it into the rules that remove those and keep the
//! rest.
//!
//! [`removed`]: HiddenContentPlan::removed

use std::collections::HashSet;
use std::sync::Arc;

use elide::PartId;
use elide::audit::review::ManualIntent;
use elide::content::{ContentCategory, ContentClass};
use elide::entity::{Entity, LabelCatalog};
use elide::modality::{Modality, ModalityLocation, Overlap};
use elide::report::Report;
use schemars::JsonSchema;
use serde::Serialize;
use uuid::Uuid;

use crate::index::HiddenItems;

/// Why a hidden-content item is removed: its label, its value, or a reviewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Removal {
    /// The request's catalog declares the label its format gave it.
    Label,
    /// A live finding, a recognizer's or a reviewer's, lies inside its value.
    Value,
    /// A reviewer removed it.
    Reviewer,
}

/// One hidden-content item, and what a pass does with it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct HiddenItem {
    /// The item's entity id: what a reviewer's decision names.
    pub id: Uuid,
    /// The part holding it, as its path within the document: empty for the
    /// document's own content.
    pub part: Vec<String>,
    /// The modality it was decoded as: `text` for a property, a comment, or a
    /// tracked change.
    pub modality: &'static str,
    /// The category of hidden content it belongs to: `metadata`,
    /// `collaboration`, ….
    pub category: ContentCategory,
    /// What hidden content it is: `properties`, `comment`, `revision`, ….
    pub class: ContentClass,
    /// The label its format gave it, or its class's reserved
    /// `hidden:<class>` label when the format gave it none.
    pub label: String,
    /// Its format's name for it, a property's key (`"dc:creator"`,
    /// `"GPSLatitude"`), when the format names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment: Option<String>,
    /// Why it is removed, or `None` when it is kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(description = "Why it is removed. Absent when it is kept.")]
    pub removal: Option<Removal>,
    /// Whether a reviewer chose to keep it, overriding a removal.
    pub kept_by_reviewer: bool,
}

/// The hidden content of a report, and which of it a pass removes.
#[derive(Debug, Clone, Default)]
pub struct HiddenContentPlan {
    items: Vec<HiddenItem>,
    /// The flagged items the pass removes.
    removed: Arc<HashSet<Uuid>>,
}

impl HiddenContentPlan {
    /// Work out the plan over every part of `report`, against the request's
    /// `catalog`.
    #[must_use]
    pub fn new(report: &Report, catalog: &LabelCatalog) -> Self {
        let index = HiddenItems::of(report);
        let mut plan = Planning::default();
        let mut refs = index.iter().peekable();
        // The index runs part by part, so each part's items are
        // planned together, against that part's entities.
        while let Some(first) = refs.next() {
            let mut group = vec![first.id];
            while let Some(next) = refs.next_if(|next| next.part == first.part) {
                group.push(next.id);
            }
            elide_runtime_core::each_modality!(|M| {
                if <M as Modality>::NAME == first.modality {
                    plan.part::<M>(report, &first.part, &group, catalog);
                }
            });
        }
        plan.finish()
    }

    /// Every hidden-content item, kept or removed, in part order.
    #[must_use]
    pub fn items(&self) -> &[HiddenItem] {
        &self.items
    }

    /// Consume the plan for its items, kept and removed, in part order.
    #[must_use]
    pub fn into_items(self) -> Vec<HiddenItem> {
        self.items
    }

    /// The flagged items this plan removes; every other flagged item is kept.
    ///
    /// The decision alone: turning it into redaction is the anonymizer's job,
    /// which removes these and keeps the rest, ahead of any policy rule.
    #[must_use]
    pub fn removed(&self) -> &Arc<HashSet<Uuid>> {
        &self.removed
    }
}

/// A plan being worked out, part by part.
#[derive(Default)]
struct Planning {
    items: Vec<HiddenItem>,
    removed: HashSet<Uuid>,
}

impl Planning {
    /// Plan the items `ids` of part `id`, held as modality `M`.
    fn part<M: Modality>(
        &mut self,
        report: &Report,
        id: &PartId,
        ids: &[Uuid],
        catalog: &LabelCatalog,
    ) {
        let Ok(part) = report.parts().get::<M>(id) else {
            return;
        };
        let entities = part.entities();
        let path: Vec<String> = id.segments().map(str::to_owned).collect();
        for item in ids.iter().filter_map(|&item| part.entity(item)) {
            let Some(flagged) = item.audit().flagged() else {
                continue;
            };
            // The reviewer's verdict, not `is_suppressed`: that is also
            // true of an item detection dropped, which no reviewer kept.
            let kept_by_reviewer = item.audit().verdict() == Some(&ManualIntent::Suppress);
            let removal = (!kept_by_reviewer)
                .then(|| removal(item, entities, catalog))
                .flatten();
            if removal.is_some() {
                self.removed.insert(item.id());
            }
            self.items.push(HiddenItem {
                id: item.id(),
                part: path.clone(),
                modality: M::NAME,
                category: flagged.class.category(),
                class: flagged.class,
                label: item.label().as_str().to_owned(),
                segment: flagged.segment.as_deref().map(str::to_owned),
                removal,
                kept_by_reviewer,
            });
        }
    }

    fn finish(self) -> HiddenContentPlan {
        HiddenContentPlan {
            items: self.items,
            removed: Arc::new(self.removed),
        }
    }
}

/// Why `item` is removed, given the `entities` of its part, or `None` when it
/// is kept.
fn removal<M: Modality>(
    item: &Entity<M>,
    entities: &[Entity<M>],
    catalog: &LabelCatalog,
) -> Option<Removal> {
    if item.audit().verdict() == Some(&ManualIntent::Confirm) {
        return Some(Removal::Reviewer);
    }
    if catalog.contains(item.label()) {
        return Some(Removal::Label);
    }
    // Any overlap, not only containment: a finding straddling the
    // item's edge still says something sensitive is in it.
    entities
        .iter()
        .any(|entity| {
            !entity.audit().is_flagged()
                && !entity.is_suppressed()
                && item.location().overlap(entity.location()) != Overlap::Disjoint
        })
        .then_some(Removal::Value)
}

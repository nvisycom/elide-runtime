//! A reviewer's [`Decision`] as a certificate shows it.

use elide::audit::AuditKind;
use elide::audit::recognition::{Flagged, Model, Pattern};
use elide::audit::review::{Included, Manual, ManualIntent};
use elide::entity::{Entity, LabelRef};
use elide::modality::Modality;
use elide::redaction::Attribution;
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A reviewer's decision about one finding: what, by whom, and when.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Decision {
    /// The [id] of the finding, withheld or disclosed in the same certificate.
    ///
    /// [id]: crate::Finding::id
    pub id: Uuid,
    /// The reviewer.
    pub by: String,
    /// What they decided, serialized in line: `"kind": "relabel"` with its
    /// `from` and `to` beside it.
    #[serde(flatten)]
    pub kind: DecisionKind,
    /// Their reason, when they gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Attribution>,
    /// When they decided.
    #[schemars(with = "String")]
    pub at: Timestamp,
}

/// What a reviewer decided about a finding, such as to suppress it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DecisionKind {
    /// Added a finding detection missed.
    Include,
    /// Marked a finding a false positive.
    Suppress,
    /// Marked a finding a true one.
    Confirm,
    /// Gave a finding another label.
    Relabel {
        /// The label it had.
        from: LabelRef,
        /// The label it was given.
        to: LabelRef,
    },
    /// Moved a finding.
    Relocate,
}

/// Append each reviewer decision on `entity`'s line to `into`, oldest first.
///
/// A relabel names the label it replaced, so the walk carries the label the
/// entity had at each point: the one it was found, flagged, or included with,
/// or last relabelled to.
pub(crate) fn decisions<M: Modality>(entity: &Entity<M>, into: &mut Vec<Decision>) {
    let mut line: Vec<_> = entity.audit().line().collect();
    line.reverse();
    let mut label: Option<&LabelRef> = None;
    for event in line {
        let (by, kind, reason) = match &event.kind {
            AuditKind::Pattern(Pattern { label: found, .. })
            | AuditKind::Model(Model { label: found, .. })
            | AuditKind::Flagged(Flagged { label: found, .. }) => {
                label = Some(found);
                continue;
            }
            AuditKind::Included(Included {
                by,
                label: found,
                attribution,
                ..
            }) => {
                label = Some(found);
                (by, DecisionKind::Include, attribution)
            }
            AuditKind::Manual(Manual {
                by,
                intent,
                attribution,
                ..
            }) => {
                let kind = match intent {
                    ManualIntent::Suppress => DecisionKind::Suppress,
                    ManualIntent::Confirm => DecisionKind::Confirm,
                    ManualIntent::Relocate => DecisionKind::Relocate,
                    ManualIntent::Relabel { label: to } => {
                        let from = label.replace(to).unwrap_or(to);
                        DecisionKind::Relabel {
                            from: from.clone(),
                            to: to.clone(),
                        }
                    }
                };
                (by, kind, attribution)
            }
            _ => continue,
        };
        into.push(Decision {
            id: entity.id(),
            by: by.to_string(),
            kind,
            reason: reason.clone(),
            at: event.timestamp,
        });
    }
}

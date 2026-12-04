//! A document's [`Activity`]: the host's events, each reviewer's
//! decisions, and the redaction, as one timeline.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::DocumentCertificate;

/// One event in a document's history that only the host saw, such as
/// its upload: `by` did `action`.
///
/// The action is the host's own: its type `A` is whatever the host
/// names its events by. A host serving the activity as data gives an
/// enum its clients can translate. The PDF prints an action by its
/// `Display`, after the actor's name, so the same history serves
/// both: `Uploaded` displays as "uploaded the file". `String`, the
/// default, is an action already worded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryEvent<A = String> {
    /// When it happened.
    #[schemars(with = "String")]
    pub at: Timestamp,
    /// Who did it: an account id, as the review names its reviewers.
    pub by: String,
    /// What they did.
    pub action: A,
}

impl<A> HistoryEvent<A> {
    /// `by` did `action` at `at`.
    pub fn new(at: Timestamp, by: impl Into<String>, action: A) -> Self {
        Self {
            at,
            by: by.into(),
            action,
        }
    }
}

/// One entry in a document's activity: who did what, and when.
///
/// `A` is the host's action type, as its [`HistoryEvent`]s give it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Activity<A = String> {
    /// When it happened.
    #[schemars(with = "String")]
    pub at: Timestamp,
    /// Who did it: an account id.
    pub by: String,
    /// What they did.
    #[serde(flatten)]
    pub kind: ActivityKind<A>,
}

/// What happened in one [`Activity`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActivityKind<A = String> {
    /// An event the host saw, as its history gave it.
    Host {
        /// What they did.
        action: A,
    },
    /// A reviewer's decisions, at their last one.
    Reviewed {
        /// How many findings they decided on, each counted once
        /// however many decisions they made about it.
        findings: usize,
    },
    /// The redaction itself.
    Redacted {
        /// How many findings the redacted file withholds.
        findings: usize,
    },
}

impl DocumentCertificate {
    /// The document's activity: `history`, the host's own events,
    /// then one entry per reviewer and one for the redaction, in the
    /// order they happened.
    ///
    /// A reviewer's entry sits at their last decision. The
    /// redaction's sits when elide recorded it, or when the
    /// certificate was issued if nothing was redacted. Entries at the
    /// same time keep that order.
    #[must_use]
    pub fn activity<A: Clone>(&self, history: &[HistoryEvent<A>]) -> Vec<Activity<A>> {
        let mut activity: Vec<Activity<A>> = history
            .iter()
            .map(|event| Activity {
                at: event.at,
                by: event.by.clone(),
                kind: ActivityKind::Host {
                    action: event.action.clone(),
                },
            })
            .collect();

        let mut reviewers: BTreeMap<&str, (BTreeSet<Uuid>, Timestamp)> = BTreeMap::new();
        for decision in &self.redaction.decisions {
            let (findings, last) = reviewers
                .entry(decision.by.as_str())
                .or_insert_with(|| (BTreeSet::new(), decision.at));
            findings.insert(decision.id);
            *last = (*last).max(decision.at);
        }
        activity.extend(
            reviewers
                .into_iter()
                .map(|(by, (findings, last))| Activity {
                    at: last,
                    by: by.to_owned(),
                    kind: ActivityKind::Reviewed {
                        findings: findings.len(),
                    },
                }),
        );

        activity.push(Activity {
            at: self.redaction.redacted_at.unwrap_or(self.issued_at),
            by: self.redacted_by.clone(),
            kind: ActivityKind::Redacted {
                findings: self.redaction.withheld.len(),
            },
        });
        activity.sort_by_key(|entry| entry.at);
        activity
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{certificate, every_section};

    /// How a host might name its own events.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
    #[serde(rename_all = "snake_case")]
    enum Host {
        Uploaded,
        Detected,
    }

    fn at(at: &str) -> Timestamp {
        at.parse().expect("a timestamp")
    }

    #[test]
    fn the_activity_merges_the_history_the_reviewers_and_the_redaction() {
        let history = [
            HistoryEvent::new(
                at("2026-11-30T16:20:00Z"),
                "ada@example.com",
                Host::Uploaded,
            ),
            HistoryEvent::new(at("2026-11-30T16:21:00Z"), "nvisy", Host::Detected),
        ];
        let activity = every_section().activity(&history);

        let entries: Vec<(&str, &ActivityKind<Host>)> = activity
            .iter()
            .map(|entry| (entry.by.as_str(), &entry.kind))
            .collect();
        assert_eq!(
            entries,
            [
                (
                    "ada@example.com",
                    &ActivityKind::Host {
                        action: Host::Uploaded
                    }
                ),
                (
                    "nvisy",
                    &ActivityKind::Host {
                        action: Host::Detected
                    }
                ),
                ("ada@example.com", &ActivityKind::Reviewed { findings: 2 }),
                ("grace@example.com", &ActivityKind::Reviewed { findings: 1 }),
                (
                    "redactor@example.com",
                    &ActivityKind::Redacted { findings: 3 }
                ),
            ],
            "the host's events, each reviewer once by the findings they \
             decided on, and the redaction counting what it withheld, in \
             time order",
        );
        assert_eq!(
            activity[2].at,
            at("2026-12-01T09:05:00Z"),
            "at the last decision"
        );
        assert_eq!(
            activity[4].at,
            at("2026-12-01T10:40:00Z"),
            "when elide redacted"
        );
    }

    #[test]
    fn a_redaction_of_nothing_sits_when_the_certificate_was_issued() {
        let certificate = certificate(0);
        let activity = certificate.activity::<String>(&[]);
        assert_eq!(
            activity,
            [Activity {
                at: certificate.issued_at,
                by: "redactor@example.com".to_owned(),
                kind: ActivityKind::Redacted { findings: 0 },
            }],
        );
    }

    #[test]
    fn an_entry_reads_flat_with_its_kind() {
        let history = [HistoryEvent::new(
            at("2026-11-30T16:20:00Z"),
            "ada@example.com",
            Host::Uploaded,
        )];
        let json = serde_json::to_value(certificate(1).activity(&history)).expect("serializes");
        assert_eq!(
            json,
            serde_json::json!([
                { "at": "2026-11-30T16:20:00Z", "by": "ada@example.com", "kind": "host", "action": "uploaded" },
                { "at": "2026-12-01T10:56:00Z", "by": "redactor@example.com", "kind": "redacted", "findings": 1 },
            ]),
        );
    }
}

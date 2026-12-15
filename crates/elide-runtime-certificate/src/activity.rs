//! A document's [`CertificateActivity`]: the host's events, each reviewer's
//! decisions, and the redaction, as one timeline.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Certificate;

/// One event in a document's history that only the host saw, such as its
/// upload: `by` did `action`.
///
/// The action is the host's own: its type `A` is whatever the host names its
/// events by. A host serving the activity as data gives an enum its clients can
/// translate. The PDF prints an action by its `Display`, after the actor's
/// name, so the same history serves both: `Uploaded` displays as "uploaded the
/// file". `String`, the default, is an action already worded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "One event in a document's history that only the host saw, such \
    as its upload: `by` did `action`. The action is the host's own, such as `uploaded`, or \
    already worded text."
)]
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
    /// One host event: `by` did `action` at `at`, ready for the activity.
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
/// `A` is the host's action type, as its [`HistoryEvent`]s give it. It reads
/// flat, its [kind] beside who and when:
/// `{ "at", "by", "kind": "reviewed", "findings": 2 }`.
///
/// [kind]: CertificateActivityKind
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "One entry in a document's activity: who did what, and when. It \
    reads flat, its kind beside who and when: \
    `{ \"at\", \"by\", \"kind\": \"reviewed\", \"findings\": 2 }`."
)]
pub struct CertificateActivity<A = String> {
    /// When it happened.
    #[schemars(with = "String")]
    pub at: Timestamp,
    /// Who did it: an account id.
    pub by: String,
    /// What they did.
    #[serde(flatten)]
    pub kind: CertificateActivityKind<A>,
}

/// What happened in one [`CertificateActivity`].
///
/// One `kind` names it, whoever's it is: `reviewed` and `redacted` with their
/// `findings`, or the host's action itself. An action whose serde form is a
/// string (`Uploaded` as `"uploaded"`) is the kind. Name no action `reviewed`
/// or `redacted`: the schema reserves those kinds for the runtime's own, and an
/// entry carrying `findings` reads back as one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[schemars(transform = one_of)]
#[schemars(
    description = "What happened in one activity entry, named by its `kind`: \
    `reviewed` and `redacted` with their `findings`, or the host's own action, such as \
    `uploaded`. `reviewed` and `redacted` are reserved for the runtime's entries."
)]
pub enum CertificateActivityKind<A = String> {
    /// A reviewer's decisions, at their last one.
    Reviewed {
        /// How many findings detection or review made they decided on, each
        /// counted once however many decisions they made about it.
        findings: usize,
        /// How many flagged items of hidden content they decided on, counted
        /// as findings are. Absent when none.
        #[serde(default, skip_serializing_if = "is_zero")]
        hidden: usize,
    },
    /// The redaction itself.
    Redacted {
        /// How many findings detection or review made the redacted file
        /// withholds.
        findings: usize,
        /// How many flagged items of hidden content it withholds. Absent when
        /// none.
        #[serde(default, skip_serializing_if = "is_zero")]
        hidden: usize,
    },
    /// An event the host saw, as its history gave it.
    ///
    /// Untagged, and last, so its action is the `kind` itself, read only when
    /// no kind of the runtime's own matched.
    #[serde(untagged)]
    #[schemars(
        description = "An event the host saw, as its history gave it: its `kind` is \
        the host's own action, read only when no kind of the runtime's own matched."
    )]
    Host {
        /// What they did.
        #[serde(rename = "kind")]
        action: A,
    },
}

/// Whether `n` is zero, to leave a count of none out of the JSON.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Describe the kinds as `oneOf`, where schemars gives an enum with an untagged
/// variant `anyOf`.
///
/// Code generators read `anyOf` beside an object's own properties as a loose
/// union, and `oneOf` as the tagged one it is. For exactly one kind to match
/// whatever the host's action type, the host's `kind` excludes the runtime's
/// own, as reading one back does: a `String` action would otherwise match
/// `"redacted"` too. The host's kind is the last, as serde requires of an
/// untagged variant.
fn one_of(schema: &mut schemars::Schema) {
    let Some(mut kinds) = schema.remove("anyOf") else {
        return;
    };
    if let Some((host, tagged)) = kinds
        .as_array_mut()
        .and_then(|kinds| kinds.split_last_mut())
    {
        let reserved: Vec<serde_json::Value> = tagged
            .iter()
            .filter_map(|kind| kind.pointer("/properties/kind/const").cloned())
            .collect();
        if let Some(kind) = host
            .pointer_mut("/properties/kind")
            .and_then(serde_json::Value::as_object_mut)
        {
            kind.insert("not".to_owned(), serde_json::json!({ "enum": reserved }));
        }
    }
    schema.insert("oneOf".to_owned(), kinds);
}

impl Certificate {
    /// The document's activity, from the host's events to the redaction.
    ///
    /// `history` gives the host's own events; the certificate adds one entry
    /// per reviewer and one for the redaction, all in the order they happened.
    ///
    /// A reviewer's entry sits at their last decision. The redaction's sits
    /// when elide recorded it, or when the certificate was issued if nothing
    /// was redacted. Entries at the same time keep that order.
    #[must_use]
    pub fn activity<A: Clone>(&self, history: &[HistoryEvent<A>]) -> Vec<CertificateActivity<A>> {
        let mut activity: Vec<CertificateActivity<A>> = history
            .iter()
            .map(|event| CertificateActivity {
                at: event.at,
                by: event.by.clone(),
                kind: CertificateActivityKind::Host {
                    action: event.action.clone(),
                },
            })
            .collect();

        let hidden: BTreeSet<Uuid> = self
            .findings()
            .filter(|finding| finding.class.is_some())
            .map(|finding| finding.id)
            .collect();
        let mut reviewers: BTreeMap<&str, (BTreeSet<Uuid>, Timestamp)> = BTreeMap::new();
        for decision in &self.decisions {
            let (decided, last) = reviewers
                .entry(decision.by.as_str())
                .or_insert_with(|| (BTreeSet::new(), decision.at));
            decided.insert(decision.id);
            *last = (*last).max(decision.at);
        }
        activity.extend(reviewers.into_iter().map(|(by, (decided, last))| {
            let flagged = decided.intersection(&hidden).count();
            CertificateActivity {
                at: last,
                by: by.to_owned(),
                kind: CertificateActivityKind::Reviewed {
                    findings: decided.len() - flagged,
                    hidden: flagged,
                },
            }
        }));

        activity.push(CertificateActivity {
            at: self.redacted_at.unwrap_or(self.issued_at),
            by: self.redacted_by.clone(),
            kind: CertificateActivityKind::Redacted {
                findings: self.withheld_by_label().values().sum(),
                hidden: self
                    .withheld
                    .iter()
                    .filter(|item| item.finding.class.is_some())
                    .count(),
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
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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

        let entries: Vec<(&str, &CertificateActivityKind<Host>)> = activity
            .iter()
            .map(|entry| (entry.by.as_str(), &entry.kind))
            .collect();
        assert_eq!(
            entries,
            [
                (
                    "ada@example.com",
                    &CertificateActivityKind::Host {
                        action: Host::Uploaded
                    }
                ),
                (
                    "nvisy",
                    &CertificateActivityKind::Host {
                        action: Host::Detected
                    }
                ),
                (
                    "ada@example.com",
                    &CertificateActivityKind::Reviewed {
                        findings: 2,
                        hidden: 0
                    }
                ),
                (
                    "grace@example.com",
                    &CertificateActivityKind::Reviewed {
                        findings: 0,
                        hidden: 1
                    }
                ),
                (
                    "redactor@example.com",
                    &CertificateActivityKind::Redacted {
                        findings: 3,
                        hidden: 1
                    }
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
            [CertificateActivity {
                at: certificate.issued_at,
                by: "redactor@example.com".to_owned(),
                kind: CertificateActivityKind::Redacted {
                    findings: 0,
                    hidden: 0,
                },
            }],
        );
    }

    #[test]
    fn every_entry_reads_flat_with_one_kind() {
        let history = [HistoryEvent::new(
            at("2026-11-30T16:20:00Z"),
            "ada@example.com",
            Host::Uploaded,
        )];
        let activity = every_section().activity(&history);
        let json = serde_json::to_value(&activity).expect("serializes");
        assert_eq!(
            json,
            serde_json::json!([
                { "at": "2026-11-30T16:20:00Z", "by": "ada@example.com", "kind": "uploaded" },
                { "at": "2026-12-01T09:05:00Z", "by": "ada@example.com", "kind": "reviewed", "findings": 2 },
                { "at": "2026-12-01T09:30:00Z", "by": "grace@example.com", "kind": "reviewed", "findings": 0, "hidden": 1 },
                { "at": "2026-12-01T10:40:00Z", "by": "redactor@example.com", "kind": "redacted", "findings": 3, "hidden": 1 },
            ]),
            "a host's action is the kind, beside the runtime's own",
        );

        let back: Vec<CertificateActivity<Host>> =
            serde_json::from_value(json).expect("reads back");
        assert_eq!(back, activity);
    }

    #[test]
    fn an_action_need_not_be_clone_or_owned() {
        /// An action a host never clones.
        #[derive(Serialize)]
        #[serde(rename_all = "snake_case")]
        enum Signed {
            Signed,
        }
        let entry = CertificateActivityKind::Host {
            action: Signed::Signed,
        };
        assert_eq!(
            serde_json::to_value(&entry).expect("serializes"),
            serde_json::json!({ "kind": "signed" }),
        );

        let json = r#"[{"at":"2026-11-30T16:20:00Z","by":"ada@example.com","kind":"uploaded"},
                       {"at":"2026-12-01T09:05:00Z","by":"ada@example.com","kind":"reviewed","findings":2}]"#;
        let read: Vec<CertificateActivity<&str>> =
            serde_json::from_str(json).expect("reads borrowed");
        assert_eq!(
            read[0].kind,
            CertificateActivityKind::Host { action: "uploaded" }
        );
        assert_eq!(
            read[1].kind,
            CertificateActivityKind::Reviewed {
                findings: 2,
                hidden: 0
            }
        );
    }

    #[test]
    fn the_schemas_are_named_after_the_certificate() {
        use schemars::JsonSchema;

        use crate::{CertificateApproval, CertificateStatus};

        assert_eq!(CertificateStatus::schema_name(), "CertificateStatus");
        assert_eq!(CertificateApproval::schema_name(), "CertificateApproval");
        assert_eq!(
            CertificateActivity::<Host>::schema_name(),
            "CertificateActivity"
        );
        assert_eq!(
            CertificateActivityKind::<Host>::schema_name(),
            "CertificateActivityKind"
        );
    }

    #[test]
    fn the_schema_reads_one_flat_kind() {
        let schema = serde_json::to_value(schemars::schema_for!(CertificateActivity<Host>))
            .expect("a schema");
        assert!(
            schema.get("anyOf").is_none(),
            "exactly one kind matches: {schema}"
        );
        let kinds: Vec<&serde_json::Value> = schema["oneOf"]
            .as_array()
            .expect("one shape per kind")
            .iter()
            .map(|shape| &shape["properties"]["kind"])
            .collect();
        assert_eq!(
            kinds,
            [
                &serde_json::json!({ "type": "string", "const": "reviewed" }),
                &serde_json::json!({ "type": "string", "const": "redacted" }),
                &serde_json::json!({
                    "description": "What they did.",
                    "$ref": "#/$defs/Host",
                    "not": { "enum": ["reviewed", "redacted"] },
                }),
            ],
        );
        assert_eq!(
            schema["$defs"]["Host"]["enum"],
            serde_json::json!(["uploaded", "detected"])
        );

        // A `String` action excludes them too, or a redaction would
        // match its kind and the host's.
        let schema =
            serde_json::to_value(schemars::schema_for!(CertificateActivity)).expect("a schema");
        assert_eq!(
            schema["oneOf"][2]["properties"]["kind"],
            serde_json::json!({
                "description": "What they did.",
                "type": "string",
                "not": { "enum": ["reviewed", "redacted"] },
            }),
        );
    }
}

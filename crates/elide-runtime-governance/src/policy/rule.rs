//! One rule inside a [`Policy`]: identity + dispatch.
//!
//! Every rule carries the same identity metadata ([`id`], [`name`],
//! [`description`]) plus a [`RuleDispatch`] picking how targets are
//! selected:
//!
//! - [`RuleDispatch::Predicated`]: one predicate, one action.
//!   Fires when the predicate holds on the candidate entity. Fast
//!   paths in the engine compile [`Predicate::LabelOneOf`] with a
//!   single label to `Rule::label`, [`Predicate::TagOneOf`] with a
//!   single tag to `Rule::tag`, everything else to
//!   `Rule::predicate`.
//! - [`RuleDispatch::Table`]: N `(label, action)` entries under
//!   one shared identity. Every entry attaches as `Rule::label`
//!   directly and answers to the same attribution.
//!   Sugar over N predicated rules with identical
//!   id/name/description: keeps templates that fan out per-label operators (HIPAA
//!   Safe Harbor `age`→clamp, `date`→generalize, remainder→erase)
//!   from ballooning to one predicated rule per label with the
//!   same identity boilerplate repeated.
//!
//! [`Policy`]: super::Policy
//! [`Predicate`]: crate::policy::Predicate
//! [`Predicate::LabelOneOf`]: crate::policy::Predicate::LabelOneOf
//! [`Predicate::TagOneOf`]: crate::policy::Predicate::TagOneOf
//! [`description`]: crate::policy::PolicyRule::description
//! [`id`]: crate::policy::PolicyRule::id
//! [`name`]: crate::policy::PolicyRule::name

use std::borrow::Cow;

use elide::entity::LabelRef;
use elide::redaction::Attribution;
use hipstr::HipStr;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::predicate::Predicate;
use crate::redaction::ModalityRedactions;

/// One rule inside a [`Policy`]: which entities it claims and how it
/// redacts them.
///
/// Identity is the UUID; `name` / `description` are display-only.
/// `dispatch` picks the selection strategy.
///
/// [`Policy`]: super::Policy
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolicyRule {
    /// Stable identifier, shared by every attachment this rule expands
    /// into.
    ///
    /// UUIDv7 is recommended. A [`table`](RuleDispatch::Table)
    /// dispatch expands into one attachment per entry, all under this
    /// UUID, so one authored rule stays one rule however many labels
    /// it dispatches over.
    ///
    /// Not carried onto the audit trail: a redaction event names
    /// the [`attribution`](Self::attribution) the rule declared, or
    /// its policy's, rather than the rule's own id.
    pub id: Uuid,
    /// Human-readable name, for display only.
    #[schemars(with = "String")]
    pub name: HipStr<'static>,
    /// Optional description for reviewers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub description: Option<HipStr<'static>>,
    /// Why this rule exists: the authority it answers to.
    ///
    /// The engine renders it into the redaction event's
    /// [`Attribution`] verbatim, so a reviewer sees the provision
    /// the rule answers to. `None` falls back to a freeform
    /// attribution under the enclosing policy's name and
    /// description — the rule itself is not named in the trail.
    ///
    /// Optional so ad-hoc and hand-authored rules stay cheap to
    /// write; the shipped templates set it on every rule.
    ///
    /// [`Attribution`]: elide::redaction::Attribution
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Why this rule exists: the authority it answers to. The engine \
        renders it into the redaction event's attribution verbatim, so a reviewer sees the \
        provision the rule answers to. Absent or `null`, the event falls back to a freeform attribution \
        under the enclosing policy's name and description, and the rule itself is not named \
        in the trail. The shipped templates set it on every rule."
    )]
    pub attribution: Option<Attribution>,
    /// How this rule selects targets and picks operators for them.
    ///
    /// See [`RuleDispatch`] for the two shipped strategies.
    pub dispatch: RuleDispatch,
}

impl PolicyRule {
    /// Flatten this rule into the one or more `(predicate, action)`
    /// pairs it attaches.
    ///
    /// [`RuleDispatch::Predicated`] yields one pair verbatim;
    /// [`RuleDispatch::Table`] yields one pair per entry with a
    /// synthetic [`Predicate::LabelOneOf`] holding that single label.
    /// The engine attaches every yielded pair under this rule's shared
    /// UUID.
    ///
    /// Iteration order is stable: `Predicated` yields once;
    /// `Table` yields in the entries' declared order.
    ///
    /// [`Predicate::LabelOneOf`]: crate::policy::Predicate::LabelOneOf
    pub fn attachments(&self) -> impl Iterator<Item = Attachment<'_>> {
        let (predicated, table) = match &self.dispatch {
            RuleDispatch::Predicated { predicate, action } => (
                Some(Attachment {
                    predicate: Cow::Borrowed(predicate),
                    action: action.as_ref(),
                }),
                &[][..],
            ),
            RuleDispatch::Table { operators } => (None, operators.as_slice()),
        };
        predicated
            .into_iter()
            .chain(table.iter().map(|entry| Attachment {
                predicate: Cow::Owned(Predicate::LabelOneOf {
                    labels: vec![entry.label.clone()],
                }),
                action: &entry.action,
            }))
    }
}

/// One `(predicate, action)` pairing a [`PolicyRule`] expands into.
///
/// A [`Predicated`] rule yields one; a [`Table`] yields one per
/// entry, each with a synthetic predicate matching that entry's
/// label. Every attachment from one rule answers to that rule's
/// attribution.
///
/// [`Predicated`]: crate::policy::RuleDispatch::Predicated
/// [`Table`]: crate::policy::RuleDispatch::Table
#[derive(Debug, Clone)]
pub struct Attachment<'a> {
    /// Which entities this attachment claims, from the rule or one
    /// table entry.
    ///
    /// The rule's own predicate is borrowed; a table entry's is the
    /// one its label implies.
    pub predicate: Cow<'a, Predicate>,
    /// The per-modality operators to run on them.
    pub action: &'a ModalityRedactions,
}

/// How a [`PolicyRule`] selects candidate entities and pairs them
/// with operators.
///
/// A rule's `dispatch`, tagged by `kind`:
/// `{ "kind": "predicated", "predicate": {...}, "action": {...} }`
/// or `{ "kind": "table", "operators": [...] }`. Nested rather than
/// flattened into the rule, so a rule rejects a field it does not
/// know. Every attachment a [`table`](Self::Table) dispatch expands
/// into shares the parent rule's identity.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuleDispatch {
    /// One predicate and one action, firing when the predicate holds on
    /// a candidate entity.
    Predicated {
        /// Entity-level predicate deciding whether the rule fires on a
        /// recognized entity.
        ///
        /// Predicates compose; see [`Predicate`] for the full grammar.
        predicate: Predicate,
        /// Per-modality redaction operators applied when the predicate
        /// matches.
        ///
        /// A modality the rule doesn't cover falls to the remaining
        /// rules, then to the policies' fallbacks in order.
        ///
        /// Boxed to keep [`RuleDispatch`]'s stack footprint
        /// small: [`ModalityRedactions`] carries four optional
        /// per-modality operator enums and dominates the variant
        /// size. `Table`'s `Vec<LabelEntry>` already heap-allocates
        /// its entries, so boxing here keeps the two variants
        /// balanced without changing the wire form.
        #[schemars(description = "Per-modality redaction operators applied when the \
            predicate matches. A modality the rule doesn't cover falls to the remaining rules, \
            then to the policies' fallbacks in order.")]
        action: Box<ModalityRedactions>,
    },
    /// N `(label, action)` entries under one shared identity,
    /// dispatched by label.
    ///
    /// Every entity whose label matches a listed [`LabelRef`] attaches
    /// the paired [`ModalityRedactions`]. Labels absent from the list
    /// are not affected by this rule and fall through to the next rule
    /// or the policy fallback.
    ///
    /// A [`Vec`] rather than a map keeps the author-supplied
    /// order: elide's anonymizer is first-match-wins, so wire
    /// order determines which entry fires when two match the
    /// same entity. Duplicate labels are the caller's bug; the
    /// engine attaches every entry, and the first one wins.
    #[schemars(description = "Label-and-action entries under one shared identity, \
        dispatched by label. An entity whose label matches a listed one gets the paired \
        action; unlisted labels fall through to the next rule or the policy fallback.\n\n\
        A list rather than a map keeps the author's order: the first matching entry wins, \
        so order decides which fires when two match the same entity.")]
    Table {
        /// Per-label operator dispatch.
        operators: Vec<LabelEntry>,
    },
}

/// One entry inside a [`RuleDispatch::Table`]: a label and its
/// per-modality operators.
///
/// Kept as a named struct rather than a `(LabelRef, ModalityRedactions)`
/// tuple so the wire JSON reads `{"label": "email", "action": {…}}`
/// instead of a positional pair.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "One entry of a `table` dispatch: a label and its per-modality \
    operators."
)]
pub struct LabelEntry {
    /// Label the entry matches on.
    pub label: LabelRef,
    /// Per-modality operators to run for matching entities.
    pub action: ModalityRedactions,
}

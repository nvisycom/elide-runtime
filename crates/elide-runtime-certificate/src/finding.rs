//! A finding as a certificate shows it: [`Withheld`] or [`Disclosed`], and why.

use std::num::NonZeroU32;

use elide::PartId;
use elide::audit::redaction::Selected;
use elide::content::ContentClass;
use elide::entity::LabelRef;
use elide::redaction::LeakProfile;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A finding's entity, part, page, label, and class, and nothing more.
///
/// It names no span or box, which would narrow down what was withheld.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Finding {
    /// The entity's id, which names its trail in the applied report and ties
    /// together the entries about it.
    pub id: Uuid,
    /// The part the finding is in.
    pub part: PartId,
    /// The 1-based page, for a paged part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<NonZeroU32>,
    /// The finding's label.
    pub label: LabelRef,
    /// The class of hidden content the finding is, when its format flagged it.
    /// Absent for a finding detection or a reviewer made, wherever it sits: an
    /// address found in a kept property has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<ContentClass>,
}

/// A finding the output hides, and the operator that hid it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Withheld {
    /// The finding.
    #[serde(flatten)]
    pub finding: Finding,
    /// The decision that hid it: the operator, the rule that chose it, and the
    /// policy's reason.
    pub selection: Selected,
    /// How much what was written in its place leaks. It can leak less than the
    /// selection's profile, when the operator's fallback did not run.
    pub leak_profile: LeakProfile,
}

/// A finding the output leaves visible, and why it was not hidden.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Disclosed {
    /// The finding.
    #[serde(flatten)]
    pub finding: Finding,
    /// Why it is visible.
    pub why: Disclosure,
}

/// Why a finding is left visible: suppressed, kept, or unchosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Disclosure {
    /// A reviewer marked it a false positive: their latest
    /// [suppression] among the certificate's [decisions] says who, why, and
    /// when.
    ///
    /// [suppression]: crate::DecisionKind::Suppress
    /// [decisions]: crate::Certificate::decisions
    Suppressed,
    /// The policy chose a treatment that leaves it as it was, such as `keep`.
    Kept {
        /// The policy's decision.
        selection: Selected,
    },
    /// No operator was chosen for it: no rule of the policy matched it.
    Unchosen,
}

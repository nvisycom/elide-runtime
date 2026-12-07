//! Authored vocabulary for redaction governance: policies and their rules.
//!
//! Beside the policies and the rules inside them are the predicates
//! that gate those rules and the operator specs the rules dispatch to.

mod origin;
mod predicate;
mod rule;
mod scope;

use elide::entity::LabelRef;
use elide::redaction::Attribution;
use hipstr::HipStr;
pub use predicate::Predicate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use self::origin::TemplateOrigin;
pub use self::rule::{LabelEntry, PolicyRule, RuleDispatch};
pub use self::scope::LabelScope;
use crate::redaction::ModalityRedactions;

/// A named governance policy: what it detects and how it redacts each
/// entity.
///
/// Identity is the UUID; `name` is display-only.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// Stable identifier, customer-supplied so re-submissions carry the
    /// same id.
    ///
    /// UUIDv7 (time-ordered) is recommended.
    pub id: Uuid,
    /// Human-readable name, for display only; it does not key anything.
    ///
    /// Names the policy in a redaction event's [`Attribution`]
    /// when a rule that fired carried no [`cited`] attribution to
    /// render.
    ///
    /// [`Attribution`]: elide::redaction::Attribution
    /// [`cited`]: elide::redaction::Attribution::Cited
    #[schemars(with = "String")]
    pub name: HipStr<'static>,
    /// Optional description for reviewers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub description: Option<HipStr<'static>>,
    /// The shipped template this policy was built from, when it
    /// was.
    ///
    /// Provenance, not fidelity: callers are expected to mutate a
    /// template's policy before submitting, so this records where
    /// the policy came from and says nothing about whether it
    /// still matches. `None` means hand-authored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "The shipped template this policy was built from, when it was. \
        Provenance, not fidelity: callers are expected to change a template's policy before \
        submitting, so this records where the policy came from and says nothing about \
        whether it still matches. Absent or `null` means hand-authored."
    )]
    pub template: Option<TemplateOrigin>,
    /// What this policy detects: one or more named, attributed
    /// label sets.
    ///
    /// The union of every scope is what this policy acts on. A
    /// label no scope names is never detected, so no rule can fire
    /// on it and the policy is inert with respect to it — whether
    /// the label is one elide ships or one the request introduced.
    ///
    /// Detecting more than the rules act on is deliberate: scope a
    /// whole regulatory category, write rules for the labels
    /// needing special treatment, and let [`fallback`] sweep the
    /// rest.
    ///
    /// [`fallback`]: Self::fallback
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<LabelScope>,
    /// Ordered rules, where the first match wins within this policy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<PolicyRule>,
    /// Per-policy catch-all, applied to any detected entity no rule
    /// claimed.
    ///
    /// It covers the policy's vocabulary and fires when no rule, in
    /// any policy, matched: every policy's rules run before any
    /// fallback. A fallback with an operator for the entity's
    /// modality halts the chain; one without, or no fallback, falls
    /// through to the next policy's fallback. [`Option`] enforces "at
    /// most one fallback per policy" at the type level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Per-policy catch-all, applied to an entity this policy's scopes \
        detect that no rule claimed. Every policy's rules run before any fallback, so it fires \
        only when no rule in any policy matched. A fallback with an operator for the entity's \
        modality halts the chain; one without, or one absent or `null`, lets the entity fall \
        through to the next policy's fallback."
    )]
    pub fallback: Option<ModalityRedactions>,
}

impl Policy {
    /// A policy named `name` with identity `id`, and nothing else set
    /// yet.
    ///
    /// It starts with no description, template, scopes, rules, or
    /// fallback.
    ///
    /// The id is required: it is the policy's identity, chosen by its
    /// author and kept across edits, so a certificate can say which
    /// policy ran. A template passes its fixed id; a caller wanting a
    /// fresh one passes `Uuid::now_v7()`.
    ///
    /// ```
    /// # use elide_runtime_governance::policy::{LabelScope, Policy};
    /// # use elide_runtime_governance::redaction::{ModalityRedactions, TextRedaction};
    /// # use elide::entity::LabelRef;
    /// let sweep = Policy::new(uuid::Uuid::now_v7(), "sweep")
    ///     .with_scopes([LabelScope::new("contact", [LabelRef::new("email_address")])])
    ///     .with_fallback(ModalityRedactions::text_and_cells(TextRedaction::Remove));
    /// ```
    pub fn new(id: Uuid, name: impl Into<HipStr<'static>>) -> Self {
        Self {
            id,
            name: name.into(),
            description: None,
            template: None,
            scopes: Vec::new(),
            rules: Vec::new(),
            fallback: None,
        }
    }

    /// The policy with `description`, a reviewer-facing note on what it
    /// is for.
    #[must_use]
    pub fn with_description(mut self, description: impl Into<HipStr<'static>>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The policy, recorded as built from the template `origin`.
    #[must_use]
    pub fn with_template(mut self, origin: TemplateOrigin) -> Self {
        self.template = Some(origin);
        self
    }

    /// The policy with `scopes` added after any it declares.
    #[must_use]
    pub fn with_scopes(mut self, scopes: impl IntoIterator<Item = LabelScope>) -> Self {
        self.scopes.extend(scopes);
        self
    }

    /// The policy with `rules` added after any it has, in order.
    #[must_use]
    pub fn with_rules(mut self, rules: impl IntoIterator<Item = PolicyRule>) -> Self {
        self.rules.extend(rules);
        self
    }

    /// The policy with `fallback` for whatever its rules do not claim.
    #[must_use]
    pub fn with_fallback(mut self, fallback: ModalityRedactions) -> Self {
        self.fallback = Some(fallback);
        self
    }

    /// Build an [`Attribution`] for a concrete rule that fired.
    ///
    /// A rule carrying an attribution passes it through verbatim, so
    /// an audit records the provision rather than prose a consumer
    /// would have to parse.
    ///
    /// Without one the attribution falls back to [`Freeform`] under
    /// the policy's own name and description.
    ///
    /// The rule's own id is not stamped: elide's [`Attribution`] names
    /// an authority, not a source record. Two rules citing the same
    /// provision — Safe Harbor's age/date table and its bulk erase
    /// both cite §164.514(b)(2) — therefore read alike in the trail.
    /// Distinguishing them means giving each a distinct attribution.
    ///
    /// [`Freeform`]: elide::redaction::Attribution::Freeform
    #[must_use]
    pub fn rule_attribution(&self, rule: &PolicyRule) -> Attribution {
        match &rule.attribution {
            Some(authored) => authored.clone(),
            None => {
                let freeform = Attribution::freeform(self.name.clone());
                match &self.description {
                    Some(description) => freeform.with_description(description.clone()).into(),
                    None => freeform.into(),
                }
            }
        }
    }

    /// Build an [`Attribution`] for a policy's `fallback`.
    ///
    /// Freeform under the policy's own name: a catch-all fires
    /// because no rule claimed the entity, so there is no provision
    /// to cite.
    #[must_use]
    pub fn fallback_attribution(&self) -> Attribution {
        // A policy whose scopes all answer to one authority can cite it:
        // CCPA and GDPR do every redaction through the fallback, so
        // without this their audit events would lose the citation their
        // scope carries.
        //
        // Compares `Option`s rather than filtering the uncited ones out,
        // so a cited scope beside an uncited one disagrees. Skipping the
        // uncited scope would stamp its labels with an authority that
        // does not cover them, which is worse than no citation at all.
        let mut declared = self.scopes.iter().map(|s| s.attribution.as_ref());
        if let Some(Some(first)) = declared.next()
            && declared.all(|other| other == Some(first))
        {
            return first.clone();
        }
        Attribution::freeform(self.name.clone())
            .with_description("policy fallback: no rule matched this entity")
            .into()
    }

    /// Every label this policy detects: the union of its
    /// [`scopes`].
    ///
    /// A label the request introduces reaches a policy the same
    /// way a shipped one does — by being scoped. The vocabulary is
    /// request-wide; a policy's scopes say which of it this policy
    /// acts on.
    ///
    /// The engine unions this across all submitted policies into
    /// the per-request `LabelCatalog` that drives recognizer
    /// dispatch, and applies it again at match time so one policy
    /// cannot act on an entity another policy pulled in.
    ///
    /// Order follows declaration order, and a label named twice
    /// appears once.
    ///
    /// [`scopes`]: Self::scopes
    #[must_use]
    pub fn label_scope(&self) -> Vec<LabelRef> {
        let mut scope: Vec<LabelRef> = Vec::new();
        let mut push = |label: LabelRef| {
            if !scope.contains(&label) {
                scope.push(label);
            }
        };
        for declared in &self.scopes {
            for label in &declared.labels {
                push(label.clone());
            }
        }
        scope
    }

    /// Whether this policy carries operators it can never run.
    ///
    /// Scopes flatten into a request-wide label catalog for
    /// analysis, but each policy's own scope gates its redaction:
    /// a rule matches an entity only when the scope contains its
    /// label. A policy declaring `LabelScope::new("x", vec![])`
    /// alongside an operator therefore contributes nothing to
    /// detection and matches nothing at redaction, while any
    /// *other* policy's labels still reach it as entities it
    /// cannot act on — detected, and silently left in place.
    ///
    /// `false` for a policy that names no operators, which redacts
    /// nothing by design, and for one whose [`scopes`] are absent
    /// rather than empty, which says nothing about coverage.
    ///
    /// [`scopes`]: Self::scopes
    #[must_use]
    pub fn scopes_nothing_it_redacts(&self) -> bool {
        let redacts = self.fallback.is_some() || !self.rules.is_empty();
        redacts && !self.scopes.is_empty() && self.label_scope().is_empty()
    }

    /// The labels of the scope named `name`, if this policy
    /// declares one.
    ///
    /// Scopes are policy-local: a rule can only name a scope its
    /// own policy declared.
    #[must_use]
    pub fn scope_named(&self, name: &str) -> Option<&[LabelRef]> {
        self.scopes
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.labels.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A policy as an author writes it, with one rule and a fallback.
    fn authored() -> serde_json::Value {
        json!({
            "id": "0190f5a0-0000-7000-8000-000000000000",
            "name": "contacts",
            "scopes": [{ "name": "contact", "labels": ["email_address"] }],
            "rules": [{
                "id": "0190f5a0-0000-7000-8000-000000000001",
                "name": "erase",
                "dispatch": {
                    "kind": "predicated",
                    "predicate": {
                        "kind": "all",
                        "predicates": [{ "kind": "label_in_scope", "scope": "contact" }],
                    },
                    "action": { "text": { "kind": "remove" } },
                },
            }],
            "fallback": { "text": { "kind": "remove" } },
        })
    }

    /// The error `value` fails to parse as a policy with.
    fn refused(value: serde_json::Value) -> String {
        serde_json::from_value::<Policy>(value)
            .expect_err("an unknown field must be refused")
            .to_string()
    }

    #[test]
    fn an_authored_policy_parses() {
        let policy: Policy = serde_json::from_value(authored()).expect("parses");
        assert!(policy.fallback.is_some());
        assert_eq!(policy.rules.len(), 1);
    }

    #[test]
    fn a_misspelled_fallback_is_refused_not_ignored() {
        // Ignored, it would leave the policy with no fallback, and
        // everything its rules do not claim would go unredacted.
        let mut value = authored();
        let fallback = value["fallback"].take();
        value["fallbak"] = fallback;
        assert!(refused(value).contains("fallbak"));
    }

    #[test]
    fn unknown_fields_are_refused_at_every_level() {
        let mut in_rule = authored();
        in_rule["rules"][0]["notes"] = json!("x");
        assert!(refused(in_rule).contains("notes"));

        let mut in_dispatch = authored();
        in_dispatch["rules"][0]["dispatch"]["priority"] = json!(1);
        assert!(refused(in_dispatch).contains("priority"));

        // The pre-rename spelling of a conjunction's members.
        let mut in_predicate = authored();
        in_predicate["rules"][0]["dispatch"]["predicate"] = json!({ "kind": "all", "all": [] });
        assert!(refused(in_predicate).contains("all"));

        let mut in_action = authored();
        in_action["fallback"]["text"] = json!({ "kind": "mask", "keep_prefx": 2 });
        assert!(refused(in_action).contains("keep_prefx"));

        // A variant without fields refuses one too, in every modality,
        // while its `kind` alone still reads.
        for (modality, kind, stray) in [
            ("text", "remove", "keep_prefix"),
            ("text", "pseudonymize", "salt"),
            ("tabular", "drop_row", "column"),
            ("image", "keep", "sigma"),
            ("audio", "cover", "hz"),
        ] {
            let mut bare = authored();
            bare["fallback"] = json!({ modality: { "kind": kind } });
            serde_json::from_value::<Policy>(bare).expect("the tag alone reads");

            let mut stray_field = authored();
            stray_field["fallback"] = json!({ modality: { "kind": kind, stray: 1 } });
            assert!(refused(stray_field).contains(stray), "{modality} `{kind}`");
        }
    }
}

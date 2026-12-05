//! Attach a [`PolicyRule`] / `fallback` onto an elide [`Anonymizer`],
//! stamping the engine-internal attribution from policy + rule
//! UUIDs and enforcing per-policy label + group scoping.
//!
//! Every predicate compiles into a closure passed to
//! [`Rule::predicate`]. A rule declared inside policy A can only
//! fire on entities whose label is in `policy.labels` (its own
//! declared vocabulary), and any [`Predicate::LabelInScope`] leaf
//! resolves against `policy.scopes`, not the shared label catalog.
//! There is no request-shared string namespace (like a synthetic
//! `group:*` tag) that another policy's [`Predicate::TagOneOf`]
//! could exploit to bypass scoping.
//!
//! The uniform closure path costs a per-entity closure call over
//! elide's indexed [`Rule::label`] / [`Rule::tag`] fast paths, but
//! those fast paths cannot enforce per-policy label scoping and
//! would let scoping become an authoring convention rather than a
//! runtime guarantee. Correctness over speed.
//!
//! [`Anonymizer`]: elide::redaction::Anonymizer
//! [`MatchContext`]: elide::redaction::MatchContext
//! [`PolicyRule`]: elide_runtime_governance::policy::PolicyRule
//! [`Predicate`]: elide_runtime_governance::policy::Predicate
//! [`Predicate::LabelInScope`]: elide_runtime_governance::policy::Predicate::LabelInScope
//! [`Predicate::TagOneOf`]: elide_runtime_governance::policy::Predicate::TagOneOf
//! [`Rule::label`]: elide::redaction::Rule::label
//! [`Rule::predicate`]: elide::redaction::Rule::predicate
//! [`Rule::tag`]: elide::redaction::Rule::tag
//!
//! Attribution always sits in elide's [`Attribution`] slot:
//! `name` from the policy's UUID, `description` from the rule's
//! UUID (or omitted for the policy fallback).
//!
//! [`Attribution`]: elide::redaction::Attribution

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use elide::entity::LabelRef;
use elide::modality::Modality;
use elide::redaction::{MatchContext, Operator, Rule};
use elide_runtime_governance::policy::{LabelScope, Policy, Predicate};
use uuid::Uuid;

/// Per-policy scoping context threaded into every predicate the
/// selector compiles. Built once per policy at attach time; every
/// rule inside that policy shares the same reference-counted copy.
///
/// - `label_scope`: the [`LabelRef`]s the policy declares across
///   its [`scopes`]. Every predicate filters by whether the
///   candidate entity's label is in this set, so a policy that
///   lists only `email_address` never fires on a `phone_number`
///   another policy pulled into the request's recognition pass.
/// - `scopes`: resolved scope name → labelset lookup, materialized
///   from the policy's [`scopes`] once. A rule can only name a
///   scope its own policy declared, which compiling the catalog
///   checks first ([`compile_catalog`]).
///
/// [`compile_catalog`]: elide_runtime_governance::compile_catalog
/// [`scopes`]: elide_runtime_governance::policy::Policy::scopes
#[derive(Clone)]
pub(in crate::redact) struct PolicyContext {
    /// The enclosing policy's UUID. Threaded into per-policy
    /// operator infrastructure lookups: `HmacHash`/`Encrypt`
    /// resolve their [`KeyProvider`] per-policy first, and
    /// [`Pseudonymize`] draws from a per-policy vault.
    ///
    /// [`KeyProvider`]: elide::redaction::operators::KeyProvider
    /// [`Pseudonymize`]: elide::redaction::operators::Pseudonymize
    pub(in crate::redact) policy_id: Uuid,
    label_scope: Arc<HashSet<LabelRef>>,
    scopes: Arc<HashMap<String, HashSet<LabelRef>>>,
}

impl PolicyContext {
    /// Materialize a policy's scoping context from its declared
    /// [`scopes`] and inline custom schemas.
    ///
    /// [`scopes`]: elide_runtime_governance::policy::Policy::scopes
    pub(in crate::redact) fn from_policy(policy: &Policy) -> Self {
        /// One scope as a lookup entry, keyed by the name a
        /// `LabelInScope` predicate cites.
        fn entry(scope: &LabelScope) -> (String, HashSet<LabelRef>) {
            let labels: HashSet<LabelRef> = scope.labels.iter().cloned().collect();
            (scope.name.to_string(), labels)
        }

        let label_scope: HashSet<LabelRef> = policy.label_scope().into_iter().collect();
        let scopes: HashMap<String, HashSet<LabelRef>> = policy.scopes.iter().map(entry).collect();
        Self {
            policy_id: policy.id,
            label_scope: Arc::new(label_scope),
            scopes: Arc::new(scopes),
        }
    }

    /// Whether the enclosing policy declared vocabulary for
    /// `label`. The gate every predicate: including the policy
    /// fallback: passes through before any per-predicate logic
    /// evaluates.
    pub(in crate::redact) fn label_scope_contains(&self, label: &LabelRef) -> bool {
        self.label_scope.contains(label)
    }
}

/// A policy with the scoping context its rules compile against.
///
/// Built once per request, before the four modalities attach: each
/// attaches every policy's rules and fallback, and the context does
/// not depend on which modality asks.
pub(in crate::redact) struct Scoped<'a> {
    /// The policy.
    pub(in crate::redact) policy: &'a Policy,
    /// Its scoping context.
    pub(in crate::redact) context: PolicyContext,
}

impl<'a> Scoped<'a> {
    /// Every policy in `policies`, in order, with its context.
    pub(in crate::redact) fn all(policies: &'a [Policy]) -> Vec<Self> {
        policies
            .iter()
            .map(|policy| Self {
                policy,
                context: PolicyContext::from_policy(policy),
            })
            .collect()
    }
}

/// The elide [`Rule`] applying `operator` wherever the policy
/// rule's [`Predicate`] matches.
///
/// Compiles the predicate into a closure that filters by
/// `context.label_scope` before evaluating the tree; a rule
/// cannot fire on labels its policy did not declare.
///
/// [`Predicate`]: elide_runtime_governance::policy::Predicate
pub(super) fn rule<M, O>(predicate: &Predicate, operator: O, context: PolicyContext) -> Rule<M>
where
    M: Modality,
    O: Operator<M> + 'static,
{
    Rule::predicate(compile_predicate::<M>(predicate.clone(), context), operator)
}

/// Compile a [`Predicate`] tree into a closure consumed by
/// [`Rule::predicate`]. The closure filters every candidate
/// entity through the enclosing policy's [`label_scope`] before
/// evaluating the tree; any [`Predicate::LabelInScope`] leaf
/// resolves against the policy's own materialized scope table.
///
/// [`label_scope`]: PolicyContext
/// [`Rule::predicate`]: elide::redaction::Rule::predicate
pub(super) fn compile_predicate<M>(
    predicate: Predicate,
    context: PolicyContext,
) -> impl Fn(&MatchContext<'_, M>) -> bool + Send + Sync + 'static
where
    M: Modality,
{
    move |cx| context.label_scope.contains(cx.entity.label()) && eval(&predicate, cx, &context)
}

fn eval<M: Modality>(
    predicate: &Predicate,
    cx: &MatchContext<'_, M>,
    context: &PolicyContext,
) -> bool {
    match predicate {
        Predicate::Confidence { min } => f32::from(cx.entity.confidence()) >= f32::from(*min),
        Predicate::LabelOneOf { labels } => labels.iter().any(|l| l == cx.entity.label()),
        Predicate::TagOneOf { tags } => cx
            .catalog
            .get(cx.entity.label())
            .is_some_and(|label| tags.iter().any(|tag| label.has_tag(tag.as_str()))),
        Predicate::LabelInScope { scope } => context
            .scopes
            .get(scope.as_str())
            .is_some_and(|labels| labels.contains(cx.entity.label())),
        Predicate::CoRef { cluster } => cx
            .entity
            .coref()
            .is_some_and(|c| c.as_str() == cluster.as_str()),
        Predicate::All { predicates } => predicates.iter().all(|p| eval(p, cx, context)),
        Predicate::Any { predicates } => predicates.iter().any(|p| eval(p, cx, context)),
        Predicate::Not { predicate } => !eval(predicate, cx, context),
    }
}

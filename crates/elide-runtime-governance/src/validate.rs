//! The checks a request must pass before its label catalog compiles.
//!
//! At least one policy. For each: it scopes at least one label, every scope a
//! rule references is one the policy declares, none is declared twice, and
//! every operator is one that can be built. For the request's own vocabulary:
//! every matcher detects a label the request introduces, within the limits on
//! what it may declare.

use std::collections::HashSet;

use elide::entity::LabelCatalog;
use elide::{Error, ErrorKind, Result};

use crate::policy::{Policy, PolicyRule, Predicate};
use crate::recognition::{CustomMatcher, MAX_MATCHERS, MAX_TERMS, MatchOn, Recognition};
use crate::redaction::{ModalityRedactions, TabularRedaction, TextRedaction};

/// Reject a request whose rule references a [`LabelScope`] name its own policy
/// didn't declare.
///
/// Scopes are local to the policy that owns them (strict per-policy namespace).
/// A rule inside policy A can reference only scopes declared in policy A's own
/// [`scopes`]: not scopes declared by policy B. Also rejects a policy declaring
/// the same scope name twice, one scoping no labels, and a request with no
/// policies. Runs before catalog compilation so an authoring typo
/// (`"gdpr_arcticle_9"`) surfaces as a [`Configuration`] error at request
/// validation time, not as a silent underfire at apply time.
///
/// [`LabelScope`]: crate::policy::LabelScope
/// [`scopes`]: crate::policy::Policy::scopes
/// [`Configuration`]: ErrorKind::Configuration
pub(crate) fn validate_policies(policies: &[Policy]) -> Result<()> {
    if policies.is_empty() {
        return Err(Error::new(
            ErrorKind::Configuration,
            "the request names no policies, so it can detect and redact nothing: \
             supply at least one policy scoping the labels to find",
        ));
    }
    for policy in policies {
        let mut known: HashSet<&str> = HashSet::new();
        for declared in &policy.scopes {
            // Duplicate names would make a `LabelInScope` rule
            // resolve one labelset while `label_scope()` unions
            // both, so recognition and redaction would disagree
            // about what the name means.
            if !known.insert(declared.name.as_str()) {
                return Err(Error::new(
                    ErrorKind::Configuration,
                    format!(
                        "policy `{}` declares scope `{}` more than once; scope names \
                         must be unique within a policy",
                        policy.id,
                        declared.name.as_str(),
                    ),
                ));
            }
        }
        for rule in &policy.rules {
            for attachment in rule.attachments() {
                check_predicate_scopes(&attachment.predicate, &known, policy, rule)?;
                check_redactions(attachment.action, policy)?;
            }
        }
        check_redactions(&ModalityRedactions::from(&policy.fallback), policy)?;
        // A policy acts only on the labels it scopes, so one scoping none
        // detects nothing and redacts nothing.
        if policy.scopes.iter().all(|scope| scope.labels.is_empty()) {
            return Err(Error::new(
                ErrorKind::Configuration,
                format!(
                    "policy `{}` scopes no labels, so it can detect and redact nothing. \
                     Name the labels the policy covers.",
                    policy.id,
                ),
            ));
        }
    }
    Ok(())
}

/// Walk a predicate tree; every [`Predicate::LabelInScope`] leaf must name a
/// scope declared by the enclosing policy. Returns the first unknown reference
/// with policy + rule context for the error message.
fn check_predicate_scopes(
    predicate: &Predicate,
    known: &HashSet<&str>,
    policy: &Policy,
    rule: &PolicyRule,
) -> Result<()> {
    match predicate {
        Predicate::LabelInScope { scope } if !known.contains(scope.as_str()) => Err(Error::new(
            ErrorKind::Configuration,
            format!(
                "policy `{}` rule `{}` references unknown label scope `{}`: \
                 the enclosing policy declares no `LabelScope` with that name",
                policy.id, rule.id, scope,
            ),
        )),
        Predicate::All { predicates } | Predicate::Any { predicates } => predicates
            .iter()
            .try_for_each(|p| check_predicate_scopes(p, known, policy, rule)),
        Predicate::Not { predicate } => check_predicate_scopes(predicate, known, policy, rule),
        _ => Ok(()),
    }
}

/// Reject a request whose matchers could not run as declared.
///
/// A request may declare at most [`MAX_MATCHERS`]; each must detect a label the
/// request introduces in its own `custom` list, not one elide ships, and a term
/// list must hold between one and [`MAX_TERMS`] terms. Compiling a pattern is
/// the provider's, which bounds what each one may compile to.
pub(crate) fn validate_matchers(
    recognition: &[Recognition],
    builtins: &LabelCatalog,
) -> Result<()> {
    let total: usize = recognition.iter().map(|r| r.matchers.len()).sum();
    if total > MAX_MATCHERS {
        return Err(Error::new(
            ErrorKind::Configuration,
            format!(
                "this request declares {total} custom matchers, over the limit of \
                 {MAX_MATCHERS}: each compiles on the request path before detection starts.",
            ),
        ));
    }
    for matcher in recognition.iter().flat_map(|r| &r.matchers) {
        if builtins.contains(&matcher.label) {
            return Err(refused(
                matcher,
                &format!(
                    "`{}` is a label elide already detects: a matcher for it would race the \
                     shipped definition. Introduce a label of your own.",
                    matcher.label.as_str(),
                ),
            ));
        }
        // Any of the request's vocabularies may declare it: they merge
        // into one catalog, so which one carries the label is moot.
        let declared = recognition
            .iter()
            .flat_map(|r| &r.custom)
            .any(|label| label.to_ref() == matcher.label);
        if !declared {
            return Err(refused(
                matcher,
                &format!(
                    "`{}` is not among the request's own `custom` labels: a matcher detects a \
                     label the request introduces, so declare it there first.",
                    matcher.label.as_str(),
                ),
            ));
        }
        if let MatchOn::Terms { terms } = &matcher.match_on {
            if terms.is_empty() {
                return Err(refused(matcher, "its term list is empty"));
            }
            if terms.len() > MAX_TERMS {
                return Err(refused(
                    matcher,
                    &format!(
                        "it lists {} terms, over the limit of {MAX_TERMS}",
                        terms.len()
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// A matcher refused for `why`.
fn refused(matcher: &CustomMatcher, why: &str) -> Error {
    Error::new(
        ErrorKind::Configuration,
        format!("custom matcher `{}` is rejected: {why}", matcher.name),
    )
}

/// Reject an operator that cannot be built as declared: a clamp side whose
/// threshold and bucket are not set together, or a date generalization that
/// reads no syntax and so would decline every value.
fn check_redactions(redactions: &ModalityRedactions, policy: &Policy) -> Result<()> {
    let cell = match &redactions.tabular {
        Some(TabularRedaction::Cell { spec }) => Some(spec),
        _ => None,
    };
    let refused = |why: String| {
        Err(Error::new(
            ErrorKind::Configuration,
            format!("policy `{}`: {why}", policy.id),
        ))
    };
    for redaction in redactions.text.iter().chain(cell) {
        match redaction {
            TextRedaction::Clamp {
                ceiling,
                ceiling_bucket,
                floor,
                floor_bucket,
                ..
            } => {
                for (side, threshold, bucket) in [
                    ("ceiling", ceiling.is_some(), ceiling_bucket.is_some()),
                    ("floor", floor.is_some(), floor_bucket.is_some()),
                ] {
                    if threshold != bucket {
                        return refused(format!(
                            "`clamp.{side}` and `clamp.{side}_bucket` must be set together"
                        ));
                    }
                }
            }
            TextRedaction::GeneralizeDate { syntaxes, .. } if syntaxes.is_empty() => {
                return refused(
                    "`generalize_date.syntaxes` is empty, so no date would be read".to_owned(),
                );
            }
            _ => {}
        }
    }
    Ok(())
}

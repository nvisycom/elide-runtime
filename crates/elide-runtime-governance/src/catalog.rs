//! Compile a slice of [`Policy`] into an [`LabelCatalog`].
//!
//! Walks every policy's [`labels`] block and unions the builtin selections and
//! the inline custom schemas into one catalog. The union is strict: an unknown
//! builtin name, two policies contributing a custom [`Label`] with the same id
//! but different contents, or a custom label whose id shadows a builtin all
//! fail the request with a [`Configuration`] error at request-compile time.
//! Silent last-write-wins semantics would let policy A's authoring intent be
//! quietly overwritten by policy B's: the wrong posture for a governance
//! surface.
//!
//! Groups do not stamp synthetic tags on the catalog. Group membership is
//! resolved by the selector when it compiles [`Predicate::LabelInScope`], so no
//! shared string namespace exists that a [`Predicate::TagOneOf`] could exploit
//! to bypass per-policy group scoping.
//!
//! Lives here because the collision policy is authoring policy: what makes a
//! *set* of policies well-formed is the same kind of question as what makes one
//! policy well-formed, and both belong to the crate that defines them. The
//! engine only consumes the catalog this produces.
//!
//! [`Label`]: elide::entity::Label
//! [`Policy`]: crate::policy::Policy
//! [`labels`]: crate::policy::Policy::label_scope
//! [`Predicate::LabelInScope`]: crate::policy::Predicate::LabelInScope
//! [`Predicate::TagOneOf`]: crate::policy::Predicate::TagOneOf
//! [`Configuration`]: ErrorKind::Configuration

use std::sync::OnceLock;

use elide::entity::LabelCatalog;
use elide::{Error, ErrorKind, Result};

use crate::policy::Policy;
use crate::recognition::Recognition;
use crate::validate::{validate_matchers, validate_policies};

/// Compile the label catalog for a request from its policy set.
///
/// Every policy contributes its [`labels`] block; builtins are resolved once
/// against the cached full builtin catalog, custom labels are inserted as-is.
///
/// Rejects the request as a [`Configuration`] error if:
///
/// - a rule references a scope its own policy never declared, a policy declares
///   a scope twice, or a policy carrying operators declares scopes but no
///   labels in any of them. These are checked first, so a catalog never
///   compiles from a policy set whose rules would resolve against the wrong
///   labels or none;
/// - a `labels.builtins` entry names a label the shipped elide catalog does not
///   know about (typo caught at request compile, not silent underfire at apply
///   time);
/// - a `labels.custom` id equals a shipped builtin id (silent builtin shadowing
///   would strip elide's carefully-curated `pii` / `phi` / `pci` tags for every
///   rule in the request);
/// - two policies contribute a `labels.custom` [`Label`] with the same id but
///   structurally different contents (byte-identical redeclaration across
///   templates is fine);
/// - there are no policies, or a policy scopes no labels. Elide reads an empty
///   catalog as a request for no entity types and detects nothing, so such a
///   request could only ever return an empty report. Failing here names the
///   cause rather than handing back a clean empty answer.
///
/// [`labels`]: crate::policy::Policy::label_scope
/// [`Label`]: elide::entity::Label
/// [`Configuration`]: ErrorKind::Configuration
pub fn compile_catalog(policies: &[Policy], recognition: &[Recognition]) -> Result<LabelCatalog> {
    validate_policies(policies)?;
    let mut catalog = LabelCatalog::new();
    // The request's own labels first: a policy scope may name one,
    // and the builtin lookup below would reject it as unknown.
    insert_custom(&mut catalog, recognition)?;
    validate_matchers(recognition, builtin_catalog())?;
    for policy in policies {
        insert_params(&mut catalog, policy)?;
    }
    Ok(catalog)
}

/// Insert the labels this request introduces.
///
/// Request-wide, so a label is declared once however many policies scope it. A
/// custom id colliding with a shipped builtin is refused: it would shadow
/// elide's own definition, and every rule naming that label would silently act
/// on the wrong schema.
fn insert_custom(catalog: &mut LabelCatalog, recognition: &[Recognition]) -> Result<()> {
    let builtins = builtin_catalog();
    for label in recognition.iter().flat_map(|r| &r.custom) {
        if builtins.contains(&label.to_ref()) {
            return Err(Error::new(
                ErrorKind::Configuration,
                format!(
                    "custom label `{}` collides with a shipped builtin: a request \
                     cannot shadow elide's own definition",
                    label.id(),
                ),
            ));
        }
        // `insert` returns what it replaced. A byte-identical
        // redeclaration is a shared vocabulary composed from two
        // sources and unions cleanly; two different definitions for
        // one id is a caller bug — glued-together vocabularies —
        // and silently keeping the last would misredact under the
        // wrong schema, tags and category.
        if let Some(replaced) = catalog.insert(label.clone())
            && &replaced != label
        {
            return Err(Error::new(
                ErrorKind::Configuration,
                format!(
                    "custom label `{}` is declared twice in this request with \
                     different contents: the engine cannot pick which schema, \
                     tags and category a rule should act under",
                    label.id(),
                ),
            ));
        }
    }
    Ok(())
}

fn insert_params(catalog: &mut LabelCatalog, policy: &Policy) -> Result<()> {
    let builtins = builtin_catalog();

    // Every label the policy's scopes name. A request's own labels
    // are already in the catalog, so a scope naming one resolves
    // through that rather than through the builtins.
    // policy-local: an earlier policy's custom schema must not make
    // this policy's reference to it resolve, or a rule could act on
    // a label its own policy never declared.
    for label_ref in policy.label_scope() {
        if catalog.contains(&label_ref) {
            continue;
        }
        let label = builtins.get(&label_ref).ok_or_else(|| {
            Error::new(
                ErrorKind::Configuration,
                format!(
                    "policy `{}` scopes label `{}`, which is neither a shipped elide \
                     builtin nor one of the request's own custom labels",
                    policy.id,
                    label_ref.as_str(),
                ),
            )
        })?;
        catalog.insert(label.clone());
    }
    Ok(())
}

/// Every label elide builds in, built once and reused for every request.
///
/// [`LabelCatalog::with_builtins`] clones every label: cheap once, wasteful
/// per request.
///
/// [`LabelCatalog::with_builtins`]: elide::entity::LabelCatalog::with_builtins
#[must_use]
pub fn builtin_catalog() -> &'static LabelCatalog {
    static BUILTINS: OnceLock<LabelCatalog> = OnceLock::new();
    BUILTINS.get_or_init(LabelCatalog::with_builtins)
}

#[cfg(test)]
mod tests {
    use elide::entity::{Label, LabelRef};
    use elide::primitive::Confidence;
    use elide::redaction::operators::{DateGranularity, DateSyntax};
    use hipstr::HipStr;
    use uuid::Uuid;

    use super::*;
    use crate::policy::{LabelScope, Policy};
    use crate::recognition::{CustomMatcher, MAX_MATCHERS, MAX_TERMS, MatchOn};
    use crate::redaction::{ClampBucket, Fallback, TabularRedaction, TextRedaction};

    const POLICY_A: Uuid = Uuid::from_u128(0x01234567_89ab_7000_8000_000000000010_u128);
    const POLICY_B: Uuid = Uuid::from_u128(0x01234567_89ab_7000_8000_000000000011_u128);

    fn policy_named(id: Uuid, scopes: Vec<LabelScope>) -> Policy {
        Policy::new(id, HipStr::from("test"), Fallback::default()).with_scopes(scopes)
    }

    /// A policy scoping `labels`, or scoping nothing when empty.
    fn policy_scoping(labels: Vec<LabelRef>) -> Policy {
        let scopes = if labels.is_empty() {
            Vec::new()
        } else {
            vec![LabelScope::new("scope", labels)]
        };
        policy_named(POLICY_A, scopes)
    }

    /// A request introducing `custom` and nothing else.
    fn introducing(custom: Vec<Label>) -> Recognition {
        Recognition {
            custom,
            matchers: Vec::new(),
        }
    }

    #[test]
    fn a_request_with_no_policies_or_a_policy_scoping_nothing_is_refused() {
        // A policy acts only on the labels it scopes: with none, or a
        // policy scoping none, the request could detect and redact nothing.
        let err = compile_catalog(&[], &[]).expect_err("no policies is refused");
        assert_eq!(err.kind(), ErrorKind::Configuration);
        assert!(err.to_string().contains("no policies"), "{err}");

        for scopes in [Vec::new(), vec![LabelScope::new("empty", Vec::new())]] {
            let bare = policy_named(POLICY_A, scopes);
            let err = compile_catalog(std::slice::from_ref(&bare), &[])
                .expect_err("a policy scoping no labels is refused");
            assert!(err.to_string().contains("scopes no labels"), "{err}");
        }
    }

    #[test]
    fn builtin_names_land_in_the_catalog() {
        let p = policy_scoping(vec![LabelRef::new("email_address")]);
        let catalog = compile_catalog(std::slice::from_ref(&p), &[]).unwrap();
        assert!(catalog.contains(&LabelRef::new("email_address")));
        assert_eq!(catalog.len(), 1);
    }

    #[test]
    fn unknown_builtin_name_fails_the_request() {
        let p = policy_scoping(vec![LabelRef::new("definitely_not_a_real_label")]);
        let err = compile_catalog(std::slice::from_ref(&p), &[])
            .expect_err("unknown builtin must reject the request");
        assert!(err.to_string().contains("definitely_not_a_real_label"));
        assert!(err.to_string().contains(&POLICY_A.to_string()));
    }

    #[test]
    fn custom_labels_land_in_the_catalog() {
        let p = policy_scoping(vec![LabelRef::new("project_code")]);
        let catalog = compile_catalog(
            std::slice::from_ref(&p),
            &[introducing(vec![Label::new(
                "project_code",
                "Project code",
            )])],
        )
        .unwrap();
        assert!(catalog.contains(&LabelRef::new("project_code")));
    }

    /// Two sources composing the same label is a shared vocabulary and unions
    /// cleanly; two *different* definitions for one id is a caller bug, and
    /// keeping the last silently would misredact under the wrong schema and
    /// tags.
    #[test]
    fn conflicting_custom_definitions_are_refused() {
        let p = policy_scoping(vec![LabelRef::new("project_code")]);
        let same = Label::new("project_code", "Project code");
        compile_catalog(
            std::slice::from_ref(&p),
            &[introducing(vec![same.clone()]), introducing(vec![same])],
        )
        .expect("a byte-identical redeclaration is one shared label");

        let err = compile_catalog(
            std::slice::from_ref(&p),
            &[
                introducing(vec![Label::new("project_code", "Project code")]),
                introducing(vec![Label::new("project_code", "Legacy code")]),
            ],
        )
        .expect_err("two different definitions for one id must be refused");
        assert_eq!(err.kind(), ErrorKind::Configuration);
        assert!(
            err.to_string().contains("project_code"),
            "the error names the label: {err}",
        );
    }

    /// A label the request introduces is shared: two policies both scoping it
    /// is one label, not a collision. Declaring it per policy is what made that
    /// a conflict to police.
    #[test]
    fn two_policies_may_scope_one_custom_label() {
        let a = policy_named(
            POLICY_A,
            vec![LabelScope::new("a", vec![LabelRef::new("project_code")])],
        );
        let b = policy_named(
            POLICY_B,
            vec![LabelScope::new("b", vec![LabelRef::new("project_code")])],
        );
        let catalog = compile_catalog(
            &[a, b],
            &[introducing(vec![Label::new(
                "project_code",
                "Project code",
            )])],
        )
        .unwrap();
        assert!(catalog.contains(&LabelRef::new("project_code")));
        assert_eq!(
            catalog.len(),
            1,
            "one label, however many policies scope it"
        );
    }

    #[test]
    fn multiple_policies_union_their_labels() {
        let a = policy_named(
            POLICY_A,
            vec![LabelScope::new(
                "scope",
                vec![LabelRef::new("email_address")],
            )],
        );
        let b = policy_named(
            POLICY_B,
            vec![LabelScope::new(
                "scope",
                vec![LabelRef::new("phone_number")],
            )],
        );
        let catalog = compile_catalog(&[a, b], &[]).unwrap();
        assert!(catalog.contains(&LabelRef::new("email_address")));
        assert!(catalog.contains(&LabelRef::new("phone_number")));
        assert_eq!(catalog.len(), 2);
    }

    #[test]
    fn custom_label_shadowing_a_builtin_fails_the_request() {
        // `email_address` is a shipped builtin; a request declaring
        // a custom label with that id would silently strip elide's
        // `contact_info`/`pii` tags for every rule in the request.
        // Reject it.
        let p = policy_scoping(vec![LabelRef::new("email_address")]);
        let err = compile_catalog(
            std::slice::from_ref(&p),
            &[introducing(vec![Label::new(
                "email_address",
                "Adresse électronique",
            )])],
        )
        .expect_err("shadowing a builtin must reject the request");
        assert!(err.to_string().contains("email_address"));
        assert!(err.to_string().contains("shadow"));
    }

    #[test]
    fn scopes_do_not_stamp_synthetic_tags_on_the_catalog() {
        // Scope membership resolves against the policy's own table
        // at predicate-evaluation time; nothing on the catalog
        // carries a `scope:*` tag a `TagOneOf` could exploit to
        // reach across policies.
        let p = policy_scoping(vec![LabelRef::new("email_address")]);
        let catalog = compile_catalog(std::slice::from_ref(&p), &[]).unwrap();
        let stamped = catalog.get(&LabelRef::new("email_address")).unwrap();
        assert!(
            !stamped
                .tags()
                .iter()
                .any(|t| t.as_str().starts_with("group:")),
            "no synthetic `group:*` tag should appear on the catalog",
        );
        // Shipped elide tags + category are preserved.
        assert!(stamped.has_tag("pii"));
        assert_eq!(
            stamped.category(),
            Some("contact"),
            "elide's category on `email_address` must survive catalog compile",
        );
    }

    /// A policy's scope is its scopes, whatever the label's origin. A
    /// request-introduced label reaches a policy by being scoped, exactly as a
    /// shipped one does.
    #[test]
    fn label_scope_is_the_union_of_the_scopes() {
        let p = policy_scoping(vec![
            LabelRef::new("email_address"),
            LabelRef::new("project_code"),
        ]);
        let scope = p.label_scope();
        assert!(scope.contains(&LabelRef::new("email_address")));
        assert!(
            scope.contains(&LabelRef::new("project_code")),
            "a custom label is scoped like any other",
        );
        assert_eq!(scope.len(), 2);
    }

    /// A request declaring `matchers`, each detecting `project_code`, which it
    /// introduces.
    fn matching(matchers: Vec<CustomMatcher>) -> Recognition {
        Recognition {
            custom: vec![Label::new("project_code", "Project code")],
            matchers,
        }
    }

    fn matcher(label: &str, match_on: MatchOn) -> CustomMatcher {
        CustomMatcher {
            label: LabelRef::new(label),
            name: "probe".to_owned(),
            confidence: Confidence::clamped(0.6),
            match_on,
        }
    }

    fn terms(count: usize) -> MatchOn {
        MatchOn::Terms {
            terms: (0..count).map(|i| format!("PRJ-{i}")).collect(),
        }
    }

    /// The reason `matchers` is refused under a policy scoping `project_code`.
    fn refusal(matchers: Vec<CustomMatcher>) -> String {
        let policy = policy_scoping(vec![LabelRef::new("project_code")]);
        let err = compile_catalog(std::slice::from_ref(&policy), &[matching(matchers)])
            .expect_err("the matchers must be refused");
        assert_eq!(err.kind(), ErrorKind::Configuration);
        err.to_string()
    }

    #[test]
    fn a_matcher_for_an_introduced_label_compiles() {
        let policy = policy_scoping(vec![LabelRef::new("project_code")]);
        let request = matching(vec![matcher("project_code", terms(2))]);
        compile_catalog(std::slice::from_ref(&policy), &[request]).expect("compiles");
    }

    #[test]
    fn a_matcher_must_detect_a_label_the_request_introduces() {
        let message = refusal(vec![matcher("email_address", terms(1))]);
        assert!(message.contains("already detects"), "{message}");

        let message = refusal(vec![matcher("cost_centre", terms(1))]);
        assert!(message.contains("`custom` labels"), "{message}");
    }

    #[test]
    fn a_term_list_must_hold_between_one_and_the_limit() {
        let message = refusal(vec![matcher("project_code", terms(0))]);
        assert!(message.contains("empty"), "{message}");

        let message = refusal(vec![matcher("project_code", terms(MAX_TERMS + 1))]);
        assert!(message.contains("over the limit"), "{message}");
    }

    #[test]
    fn a_request_declares_at_most_the_matcher_limit() {
        let message = refusal(vec![matcher("project_code", terms(1)); MAX_MATCHERS + 1]);
        assert!(message.contains("custom matchers"), "{message}");
    }

    /// A clamp side applies only with both its threshold and its bucket, so
    /// setting one alone is refused, naming the policy.
    #[test]
    fn a_clamp_side_needs_its_threshold_and_bucket_together() {
        let clamp = |ceiling, ceiling_bucket| TextRedaction::Clamp {
            ceiling,
            ceiling_bucket,
            floor: None,
            floor_bucket: None,
            fallback: None,
        };
        let policy = |redaction: TextRedaction| Policy {
            fallback: Fallback {
                text: redaction.clone(),
                tabular: TabularRedaction::Cell { spec: redaction },
                ..Fallback::default()
            },
            ..policy_scoping(vec![LabelRef::new("age")])
        };

        let paired = policy(clamp(Some(90.0), Some(ClampBucket::Plain("90+".into()))));
        compile_catalog(std::slice::from_ref(&paired), &[]).expect("a paired side compiles");

        let unpaired = policy(clamp(Some(90.0), None));
        let err = compile_catalog(std::slice::from_ref(&unpaired), &[])
            .expect_err("a threshold without a bucket is refused");
        assert_eq!(err.kind(), ErrorKind::Configuration);
        let message = err.to_string();
        assert!(message.contains("clamp.ceiling"), "{message}");
        assert!(message.contains(&POLICY_A.to_string()), "{message}");
    }

    /// A date generalization reads a value in one of its syntaxes, so one
    /// listing none would decline, and so erase, every date: it is refused.
    #[test]
    fn a_date_generalization_needs_a_syntax() {
        let generalize = |syntaxes| TextRedaction::GeneralizeDate {
            granularity: DateGranularity::Year,
            syntaxes,
            fallback: None,
        };
        let policy = |redaction: TextRedaction| Policy {
            fallback: Fallback {
                text: redaction.clone(),
                tabular: TabularRedaction::Cell { spec: redaction },
                ..Fallback::default()
            },
            ..policy_scoping(vec![LabelRef::new("date_of_birth")])
        };

        let iso = policy(generalize(vec![DateSyntax::Iso8601]));
        compile_catalog(std::slice::from_ref(&iso), &[]).expect("a syntax compiles");

        let none = policy(generalize(Vec::new()));
        let err =
            compile_catalog(std::slice::from_ref(&none), &[]).expect_err("no syntax is refused");
        assert_eq!(err.kind(), ErrorKind::Configuration);
        let message = err.to_string();
        assert!(message.contains("generalize_date.syntaxes"), "{message}");
        assert!(message.contains(&POLICY_A.to_string()), "{message}");
    }
}

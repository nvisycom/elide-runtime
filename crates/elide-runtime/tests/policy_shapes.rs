//! End-to-end tests for the wire shapes in [`elide_runtime_governance`]:
//! per-label table rules, label-group predicates, and any other policy-side
//! sugar the engine flattens at compile time.
//!
//! Runs against the plaintext sample so assertions can inspect the per-entity
//! trail directly.

mod support;

use elide::ErrorKind;
use elide::audit::AuditKind;
use elide::entity::{Label, LabelLocale, LabelRef};
use elide::modality::text::Text;
use elide::primitive::{Confidence, LanguageTag};
use elide::redaction::Attribution;
use elide::report::AppliedReport;
use elide::schema::Schema;
use elide_runtime::governance::recognition::Recognition;
use elide_runtime::provider::RequestContext;
use elide_runtime::{AnonymizeRequest, PendingReport};
use elide_runtime_governance::policy::{
    LabelEntry, LabelScope, Policy, PolicyRule, Predicate, RuleDispatch,
};
use elide_runtime_governance::recognition::{CustomMatcher, MatchOn};
use elide_runtime_governance::redaction::{ModalityRedactions, TextRedaction};
use support::{
    REDACTOR, RootPart, SAMPLE_NAME, analyze_with, anonymize, assert_err, body, doc, engine,
    expect_err, redact, remove, removing, round_trip, rule, sample, scoped,
};
use uuid::Uuid;

/// Count redaction events on every text-modality entity of the applied report
/// whose label matches `label`. A redaction event is stamped once per operator
/// run, so this is the number of operator hits on the labeled entities.
fn redaction_hits(report: &AppliedReport, label: &str) -> usize {
    let Some(entities) = report.root::<Text>().ok().map(|part| part.entities()) else {
        return 0;
    };
    entities
        .iter()
        .filter(|e| e.label().as_str() == label)
        .flat_map(|e| e.audit().events().iter())
        .filter(|e| matches!(e.kind, AuditKind::Redacted(_)))
        .count()
}

/// The attribution the redaction of the first `label` entity in `report`'s text
/// body was stamped with.
#[track_caller]
fn attribution_of<'a>(report: &'a AppliedReport, label: &str) -> &'a Attribution {
    report
        .text_entities()
        .iter()
        .find(|e| e.label().as_str() == label)
        .and_then(|entity| {
            entity
                .audit()
                .applied_selection()
                .and_then(|selection| selection.attribution.as_ref())
        })
        .unwrap_or_else(|| panic!("the redaction of {label} must stamp an attribution"))
}

/// A policy detecting the custom `employee_id` label, with no operators: the
/// request introduces the label and how to find it.
fn employee_id_policy() -> Policy {
    scoped("custom", "internal", &["employee_id"])
}

/// A request introducing the custom `employee_id` label, found by a matcher on
/// `on`.
fn employee_id_request(on: MatchOn) -> RequestContext {
    RequestContext::new().with_recognition([Recognition {
        custom: vec![Label::new("employee_id", "Employee ID")],
        matchers: vec![CustomMatcher {
            label: LabelRef::new("employee_id"),
            name: "employee-id".into(),
            confidence: Confidence::clamped(0.6),
            match_on: on,
        }],
    }])
}

/// Assert that a `RuleDispatch` routes each label to its paired operator: both
/// email and phone entities in the sample get a redaction event, driven by the
/// table under one shared UUID.
#[tokio::test]
async fn table_rule_dispatches_per_label_under_one_identity() {
    let engine = engine();
    let table = PolicyRule {
        id: Uuid::now_v7(),
        name: "contact-sweep".into(),
        description: None,
        attribution: None,
        dispatch: RuleDispatch::Table {
            operators: vec![
                LabelEntry {
                    label: LabelRef::new("email_address"),
                    action: remove(),
                },
                LabelEntry {
                    label: LabelRef::new("phone_number"),
                    action: ModalityRedactions::text(TextRedaction::Replace {
                        template: "[phone]".to_owned(),
                    }),
                },
            ],
        },
    };
    let policy = Policy {
        rules: vec![table],
        // The table targets both; the scope must detect both.
        ..scoped("contact-info", "scope", &["email_address", "phone_number"])
    };

    let anonymized = redact(&engine, sample(), std::slice::from_ref(&policy), REDACTOR).await;

    assert!(
        redaction_hits(&anonymized.report, "email_address") >= 1,
        "email entries in the sample should each get a redaction event",
    );
    assert!(
        redaction_hits(&anonymized.report, "phone_number") >= 1,
        "phone entries in the sample should each get a redaction event",
    );

    // The interesting invariant: each label routes to *its own*
    // operator. Inspect the redacted body: the phone entries must
    // read `[phone]` (Replace template), and the raw email address
    // must be gone (Remove). Both are strong enough that a bug
    // routing everything through one operator would trip them.
    let body = body(&anonymized);
    assert!(
        body.contains("[phone]"),
        "phone entries must render as the Replace template `[phone]`; body was:\n{body}",
    );
    assert!(
        !body.contains("jane.doe@example.com"),
        "email entries must be erased, not replaced; body was:\n{body}",
    );

    // Both labels dispatch through the one rule, so both redaction
    // events answer to the same authority.
    let authority_of = |label: &str| match attribution_of(&anonymized.report, label) {
        Attribution::Freeform(freeform) => freeform.name.to_string(),
        Attribution::Cited(_) => panic!("{label} must carry a freeform redaction attribution"),
    };
    assert_eq!(
        authority_of("email_address"),
        "contact-info",
        "an untitled rule attributes to its policy",
    );
    assert_eq!(
        authority_of("email_address"),
        authority_of("phone_number"),
        "both labels dispatch through the one rule, under one identity",
    );
}

/// A `Predicate::LabelInScope` predicate drives the same redaction path as a
/// `TagOneOf` over the synthetic `group:<name>` tag - asserts the group
/// compilation and predicate rewrite are wired end-to-end.
#[tokio::test]
async fn label_in_group_predicate_fires_on_grouped_labels() {
    let engine = engine();
    let policy = Policy {
        rules: vec![rule(
            "erase-contacts",
            Predicate::LabelInScope {
                scope: "contact_info".to_owned(),
            },
            remove(),
        )],
        ..scoped("sweep", "contact_info", &["email_address", "phone_number"])
    };

    let anonymized = redact(&engine, sample(), std::slice::from_ref(&policy), REDACTOR).await;

    assert!(
        redaction_hits(&anonymized.report, "email_address") >= 1,
        "email entries fall in the group and must be redacted",
    );
    assert!(
        redaction_hits(&anonymized.report, "phone_number") >= 1,
        "phone entries fall in the group and must be redacted",
    );
    // Not asserting "non-group labels untouched" here: elide
    // clusters overlapping detections and stamps the winner's
    // redaction event on every cluster member, so a non-group
    // label overlapping a group-label detection can carry a
    // redaction event without being *matched* by the group rule.
    // The positive checks above are sufficient to prove the
    // group predicate wired through the compile path.
}

/// Per-policy label scoping: a rule inside policy A cannot fire on an entity
/// whose label another policy contributed to the request-wide recognition pass.
/// Policy A lists only `email_address`; its `TagOneOf { tags: ["pii"] }` rule
/// must NOT match `phone_number` entities that policy B enabled.
#[tokio::test]
async fn per_policy_label_scoping_blocks_cross_policy_tag_bleed() {
    let engine = engine();
    let policy_a = Policy {
        rules: vec![rule(
            "erase-pii",
            Predicate::TagOneOf {
                tags: vec!["pii".to_owned()],
            },
            remove(),
        )],
        // A TagOneOf rule names no label, so the scope is what
        // bounds which entities it can reach.
        ..scoped("email-only", "scope", &["email_address"])
    };
    // Policy B contributes `phone_number` to the request's
    // recognition vocabulary. Without it the entity is never
    // detected and the zero-hit assertion below would pass for
    // the wrong reason. No rules: policy B only contributes
    // vocabulary.
    let policy_b = scoped("phone-only-no-rules", "scope", &["phone_number"]);

    let policies = vec![policy_a, policy_b];
    let anonymized = redact(&engine, sample(), &policies, REDACTOR).await;

    assert!(
        redaction_hits(&anonymized.report, "email_address") >= 1,
        "policy A declares email_address and matches its own pii \
         tag: email must be redacted",
    );
    assert_eq!(
        redaction_hits(&anonymized.report, "phone_number"),
        0,
        "policy A does NOT declare phone_number; its tag-based rule \
         must not fire on B's vocabulary. Per-policy scoping is the \
         invariant.",
    );
}

/// Fallbacks compose across policies via a two-pass attach: every policy's
/// rules attach first, then every policy's fallback. A coarse baseline policy's
/// fallback must NOT shadow a subsequent specific policy's rule on the same
/// label; the specific rule wins because it was attached before the fallback in
/// the elide rule chain.
#[tokio::test]
async fn coarse_fallback_does_not_shadow_specific_later_rule() {
    let engine = engine();
    // Coarse baseline says "erase" as a catch-all, sweeping
    // whatever its scope detects.
    let coarse = removing(scoped(
        "coarse-baseline",
        "scope",
        &["email_address", "phone_number"],
    ));
    let specific = Policy {
        rules: vec![rule(
            "replace-email",
            Predicate::LabelOneOf {
                labels: vec![LabelRef::new("email_address")],
            },
            ModalityRedactions::text(TextRedaction::Replace {
                template: "[replaced-email]".to_owned(),
            }),
        )],
        // Refines just email; the coarse policy keeps the rest.
        ..scoped("specific-refinement", "scope", &["email_address"])
    };

    let policies = vec![coarse, specific];
    let anonymized = redact(&engine, sample(), &policies, REDACTOR).await;

    let body = body(&anonymized);
    assert!(
        body.contains("[replaced-email]"),
        "specific policy's Replace rule must win over the coarse policy's \
         Remove fallback because fallbacks attach after every policy's rules \
         (two-pass). Body:\n{body}",
    );
    assert!(
        !body.contains("jane.doe@example.com"),
        "the original email must be replaced (not left intact). Body:\n{body}",
    );
}

/// The engine rejects a rule inside policy A that references a group name only
/// policy B declares: groups are per-policy namespaces (strict scoping),
/// enforced at request-compile before any redaction runs.
#[tokio::test]
async fn cross_policy_group_reference_fails_the_request() {
    let engine = engine();
    // No groups declared here.
    let policy_a = Policy {
        rules: vec![rule(
            "borrow-from-b",
            Predicate::LabelInScope {
                scope: "contact_info".to_owned(),
            },
            remove(),
        )],
        ..scoped("borrower", "scope", &["email_address"])
    };
    let policy_b = scoped("declares-group", "contact_info", &["email_address"]);

    let err = expect_err!(
        engine
            .analyze(sample(), &[policy_a, policy_b], &RequestContext::new())
            .await,
        "policy A must not reach into policy B's groups"
    );
    let msg = err.to_string();
    assert!(
        msg.contains("contact_info"),
        "error must name the unresolved group; got: {msg}",
    );
}

/// Two scopes sharing a name make `LabelInScope` resolve one labelset while
/// `label_scope()` unions both, so recognition and redaction would disagree
/// about what the name means. Reject the request instead.
#[tokio::test]
async fn duplicate_scope_names_fail_the_request() {
    let engine = engine();
    let policy = Policy::new(Uuid::now_v7(), "ambiguous")
        .with_scopes(vec![
            LabelScope::new("contact", vec![LabelRef::new("email_address")]),
            LabelScope::new("contact", vec![LabelRef::new("phone_number")]),
        ])
        .with_rules(vec![rule(
            "erase-contact",
            Predicate::LabelInScope {
                scope: "contact".to_owned(),
            },
            remove(),
        )]);

    let err = expect_err!(
        engine
            .analyze(
                sample(),
                std::slice::from_ref(&policy),
                &RequestContext::new(),
            )
            .await,
        "a duplicate scope name must reject the request"
    );
    let msg = err.to_string();
    assert!(msg.contains("contact"), "error must name the scope: {msg}");
    assert!(
        msg.contains("more than once"),
        "error must say why it was rejected: {msg}",
    );
}

/// A policy that redacts entirely through its fallback still cites the
/// authority its scope carries. Without this, CCPA and GDPR would lose their
/// regulatory attribution: every one of their redactions runs through the
/// fallback.
#[tokio::test]
async fn fallback_carries_the_scope_attribution() {
    let engine = engine();
    let cited = Attribution::from(
        Attribution::cited("CCPA", "Cal. Civ. Code §1798.140(v)(1)")
            .with_rationale("personal information"),
    );
    let policy = removing(
        Policy::new(Uuid::now_v7(), "sweep-everything").with_scopes(vec![
            LabelScope::new("pi", vec![LabelRef::new("email_address")])
                .with_attribution(cited.clone()),
        ]),
    );

    let anonymized = redact(&engine, sample(), std::slice::from_ref(&policy), REDACTOR).await;

    assert_eq!(
        *attribution_of(&anonymized.report, "email_address"),
        cited,
        "fallback must cite the scope's authority, not a generic label",
    );
}

/// A cited scope beside an uncited one is ambiguous: stamping the citation on
/// entities from the uncited scope would attribute a redaction to an authority
/// that does not cover it. The fallback falls back to the policy's own name
/// instead.
#[tokio::test]
async fn mixed_scope_attribution_does_not_borrow_a_citation() {
    let engine = engine();
    let policy = removing(Policy::new(Uuid::now_v7(), "half-cited").with_scopes(vec![
            LabelScope::new("cited", vec![LabelRef::new("email_address")]).with_attribution(
                Attribution::from(
                    Attribution::cited("CCPA", "Cal. Civ. Code §1798.140(v)(1)")
                        .with_rationale("personal information"),
                ),
            ),
            // No attribution: `phone_number` answers to nothing the
            // policy declared.
            LabelScope::new("uncited", vec![LabelRef::new("phone_number")]),
        ]));

    let anonymized = redact(&engine, sample(), std::slice::from_ref(&policy), REDACTOR).await;

    let attribution = attribution_of(&anonymized.report, "phone_number");
    assert!(
        matches!(attribution, Attribution::Freeform(f) if f.name == "half-cited"),
        "a mixed-attribution policy must not borrow one scope's citation, got: {:?}",
        attribution,
    );
}

/// A scope with no labels contributes nothing to detection, and a rule matches
/// an entity only when the scope contains its label, so the policy's operators
/// match nothing — while another policy's labels still reach it as entities it
/// cannot act on. The request used to succeed, handing back a document that
/// looked processed.
///
/// The empty-scoped policy rides alongside one that names a label, so the
/// request-level "no labels at all" check cannot be what rejects it.
#[tokio::test]
async fn a_policy_scoping_no_labels_is_rejected() {
    let engine = engine();
    let detects = scoped("detects", "contact", &["email_address"]);
    let policy = removing(scoped("empty-scope", "everything", &[]));
    let empty_scope_id = policy.id;

    // The error names the offending policy, not the request.
    assert_err!(
        engine
            .analyze(sample(), &[detects, policy], &RequestContext::new())
            .await,
        ErrorKind::Configuration,
        &empty_scope_id.to_string(),
        "a policy that can redact nothing it detects must be rejected"
    );
}

/// The counterpart: a policy with no scopes *at all* says nothing about
/// coverage and stays legal, as does one that redacts nothing. Only "declares
/// scopes, names no labels, and carries an operator" is incoherent.
///
/// Each shape rides alongside a policy that does name a label: a request naming
/// no labels at all is rejected separately, and pairing them keeps that from
/// masking the shape under test.
#[tokio::test]
async fn a_policy_with_no_scopes_or_no_operators_is_fine() {
    let engine = engine();
    let detects = scoped("detects", "contact", &["email_address"]);

    let no_scopes = removing(Policy::new(Uuid::now_v7(), "no-scopes"));
    engine
        .analyze(
            sample(),
            &[detects.clone(), no_scopes],
            &RequestContext::new(),
        )
        .await
        .expect("absent scopes say nothing about coverage");

    let no_operators = scoped("no-operators", "everything", &[]);
    engine
        .analyze(sample(), &[detects, no_operators], &RequestContext::new())
        .await
        .expect("a policy that redacts nothing is a legitimate no-op");
}

/// A request that names no labels anywhere can only ever return an empty
/// report, since elide reads an empty catalog as a request for no entity types.
/// It is refused rather than answered with a clean empty result a caller cannot
/// distinguish from a clean document.
#[tokio::test]
async fn a_request_naming_no_labels_is_rejected() {
    let engine = engine();

    // The error says what is missing.
    assert_err!(
        engine.analyze(sample(), &[], &RequestContext::new()).await,
        ErrorKind::Configuration,
        "no labels to detect",
        "a request that can detect nothing must be rejected"
    );
}

/// A custom label is only vocabulary; a matcher is what finds it. Both arms
/// reach the document: a regex over the text, and a literal term list.
#[tokio::test]
async fn a_custom_matcher_detects_and_redacts_its_label() {
    async fn redact_by(on: MatchOn, text: &'static str) -> String {
        let engine = engine();
        // The request introduces the label and how to find it; the
        // policy only says what happens to it once found.
        let policy = removing(employee_id_policy());
        let request = employee_id_request(on);
        let document = || doc(SAMPLE_NAME, text.as_bytes());
        let policies = std::slice::from_ref(&policy);
        let pending = analyze_with(&engine, document(), policies, &request).await;
        body(&anonymize(&engine, document(), pending, policies, REDACTOR).await)
    }

    let by_pattern = redact_by(
        MatchOn::Pattern {
            pattern: r"EMP-\d{4}".to_owned(),
        },
        "Employee EMP-4471 filed it.",
    )
    .await;
    assert!(
        !by_pattern.contains("EMP-4471"),
        "a regex matcher redacts its label: {by_pattern}",
    );

    let by_group = redact_by(
        MatchOn::Pattern {
            pattern: r"badge:\s*(?P<entity>\d{5})".to_owned(),
        },
        "Her badge: 12345 expired.",
    )
    .await;
    assert_eq!(
        by_group, "Her badge:  expired.",
        "an `entity` group narrows the span to itself",
    );

    let by_terms = redact_by(
        MatchOn::Terms {
            terms: vec!["Initech".to_owned(), "Acme".to_owned()],
        },
        "Contract with Initech signed.",
    )
    .await;
    assert!(
        !by_terms.contains("Initech"),
        "a term matcher redacts its label: {by_terms}",
    );
}

/// A matcher the engine cannot honour is refused, not ignored: a
/// silently-dropped matcher would leave the caller believing their label is
/// detected while nothing looks for it.
#[tokio::test]
async fn a_matcher_the_engine_cannot_honour_is_refused() {
    async fn refuse(on: MatchOn) -> ErrorKind {
        let policy = employee_id_policy();
        let request = employee_id_request(on);
        let err = expect_err!(
            engine()
                .analyze(sample(), std::slice::from_ref(&policy), &request)
                .await,
            "a matcher the engine cannot honour must be refused"
        );
        err.kind()
    }

    for broken in [
        MatchOn::Pattern {
            pattern: "([unclosed".to_owned(),
        },
        MatchOn::Terms { terms: Vec::new() },
    ] {
        assert_eq!(refuse(broken).await, ErrorKind::Configuration);
    }
}

/// A label named in many languages digests the same on every read: its
/// localizations serialize in key order, not a hash map's, so a pending report
/// carrying it reads back against the digest it was written with every time.
#[tokio::test]
async fn a_pending_report_with_a_localized_vocabulary_reads_back_every_time() {
    let engine = engine();
    let policy = removing(employee_id_policy());
    let label = ["de", "es", "fr", "it", "ja", "nl", "pl", "pt", "sv", "uk"]
        .into_iter()
        .fold(Label::new("employee_id", "Employee ID"), |label, tag| {
            let language = LanguageTag::parse(tag).expect("a valid tag");
            label.with_localization(language, LabelLocale::new(format!("employee id ({tag})")))
        });
    let mut request = employee_id_request(MatchOn::Pattern {
        pattern: r"EMP-\d{4}".to_owned(),
    });
    request.recognition[0].custom = vec![label];
    let document = doc(SAMPLE_NAME, b"Employee EMP-4471 filed.");

    let mut pending =
        analyze_with(&engine, document, std::slice::from_ref(&policy), &request).await;
    for _ in 0..20 {
        pending = round_trip(&pending);
    }
}

/// The request's vocabulary is recorded onto the pending report, so a stateless
/// host that persists one and comes back still redacts its custom labels.
///
/// Without it, anonymize compiles a catalog that has never heard of the label:
/// the entity is detected, nothing matches it, and the document comes back with
/// the finding intact under a clean `Ok` — the failure this recording exists to
/// prevent.
#[tokio::test]
async fn the_vocabulary_survives_a_pending_report_round_trip() {
    let engine = engine();
    let policy = removing(employee_id_policy());
    let policies = std::slice::from_ref(&policy);
    let request = employee_id_request(MatchOn::Pattern {
        pattern: r"EMP-\d{4}".to_owned(),
    });
    let document = || doc(SAMPLE_NAME, b"Employee EMP-4471 filed.");

    let pending = analyze_with(&engine, document(), policies, &request).await;

    // The round trip a stateless host makes between the two passes.
    let restored = round_trip(&pending);
    assert!(
        !restored.replay.recognition.is_empty(),
        "the vocabulary rides along with the pending report",
    );

    let text = body(&anonymize(&engine, document(), restored, policies, REDACTOR).await);
    assert!(
        !text.contains("EMP-4471"),
        "the custom label still redacts after the round trip: {text}",
    );
}

/// A pending report whose vocabulary is gone is refused rather than anonymized
/// against a catalog that cannot resolve its labels.
///
/// Twice over. Dropped on the wire, the pending report no longer matches its
/// digest and is refused as it is read back. Dropped from a pending report held
/// in memory, `compile_catalog` rejects the policy's scope naming a label it
/// cannot resolve. Pinned because the alternative is the silent one — redacting
/// nothing and reporting success.
#[tokio::test]
async fn a_pending_report_without_its_vocabulary_is_refused() {
    let engine = engine();
    let policy = removing(employee_id_policy());
    let request = employee_id_request(MatchOn::Pattern {
        pattern: r"EMP-\d{4}".to_owned(),
    });
    let document = || doc(SAMPLE_NAME, b"Employee EMP-4471 filed.");

    let pending = analyze_with(&engine, document(), std::slice::from_ref(&policy), &request).await;

    // Strip the vocabulary on the wire: the digest catches it.
    let mut wire = serde_json::to_value(&pending).expect("the pending report serializes");
    wire["replay"]
        .as_object_mut()
        .expect("a replay is a JSON object")
        .remove("recognition")
        .expect("the vocabulary was serialized");
    let stripped = serde_json::to_string(&wire).expect("re-serializes");
    let mut de = serde_json::Deserializer::from_str(&stripped);
    let err = expect_err!(
        Schema::builtin().read::<PendingReport, _>(&pending.digest(), &mut de),
        "a pending report stripped of its vocabulary must not read back"
    );
    assert_eq!(err.kind(), ErrorKind::Integrity, "{err}");

    // Strip it in memory: the catalog cannot resolve the label.
    let mut stripped = pending;
    stripped.replay.recognition.clear();
    // The error names the label it cannot resolve.
    assert_err!(
        engine
            .anonymize(
                document(),
                stripped,
                &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
            )
            .await,
        ErrorKind::Configuration,
        "employee_id",
        "anonymizing without the vocabulary must not report success"
    );
}

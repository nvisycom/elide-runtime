//! End-to-end tests for the wire shapes in [`elide_schema`]:
//! per-label table rules, label-group predicates, and any other
//! policy-side sugar the engine flattens at compile time.
//!
//! Runs against the plaintext sample so assertions can inspect the
//! per-entity provenance chain directly.

mod support;

use bytes::Bytes;
use elide::ErrorKind;
use elide::audit::AuditKind;
use elide::entity::{Label, LabelRef};
use elide::modality::text::Text;
use elide::primitive::Confidence;
use elide::redaction::Attribution;
use elide::report::AppliedReport;
use elide_pipeline::file::Document;
use elide_pipeline::provider::{Deployment, Provider, Recognition, RequestContext};
use elide_pipeline::{AnonymizeRequest, Audit, Engine};
use elide_schema::policy::{LabelEntry, LabelScope, Policy, PolicyRule, Predicate, RuleDispatch};
use elide_schema::recognition::{CustomMatcher, MatchOn};
use elide_schema::redaction::{ModalityRedactions, TextRedaction};
use support::SoleDocument;

/// Who runs every redaction here, as its certificate names them.
const REDACTOR: &str = "redactor@example.com";

const SAMPLE_TXT: &[u8] = include_bytes!("testdata/sample.txt");

fn engine() -> Engine {
    Engine::new(Provider::new(Deployment::default()))
}

fn raw_txt() -> Document {
    Document::new("sample.txt", Bytes::from_static(SAMPLE_TXT))
}

fn default_spec() -> RequestContext {
    RequestContext::new()
}

/// Count redaction events on every text-modality entity of
/// the applied report whose label matches `label`. A redaction event is
/// stamped once per operator run, so this is the number of
/// operator hits on the labeled entities.
fn redaction_hits(report: &AppliedReport, label: &str) -> usize {
    let Some(entities) = report.document::<Text>().ok().map(|part| part.entities()) else {
        return 0;
    };
    entities
        .iter()
        .filter(|e| e.label().as_str() == label)
        .flat_map(|e| e.audit().events().iter())
        .filter(|e| matches!(e.kind, AuditKind::Redacted(_)))
        .count()
}

/// Assert that a `RuleDispatch` routes each label to its paired
/// operator: both email and phone entities in the sample get a
/// redaction event, driven by the table under one shared UUID.
#[tokio::test]
async fn table_rule_dispatches_per_label_under_one_identity() {
    let engine = engine();
    let table = PolicyRule {
        id: uuid::Uuid::now_v7(),
        name: "contact-sweep".into(),
        description: None,
        attribution: None,
        dispatch: RuleDispatch::Table {
            operators: vec![
                LabelEntry {
                    label: LabelRef::new("email_address"),
                    action: ModalityRedactions {
                        text: Some(TextRedaction::Remove),
                        ..Default::default()
                    },
                },
                LabelEntry {
                    label: LabelRef::new("phone_number"),
                    action: ModalityRedactions {
                        text: Some(TextRedaction::Replace {
                            template: "[phone]".to_owned(),
                        }),
                        ..Default::default()
                    },
                },
            ],
        },
    };
    let policy = Policy {
        id: uuid::Uuid::now_v7(),
        name: "contact-info".into(),
        // The table targets both; the scope must detect both.
        scopes: vec![LabelScope::new(
            "scope",
            vec![
                LabelRef::new("email_address"),
                LabelRef::new("phone_number"),
            ],
        )],
        rules: vec![table],
        ..Policy::default()
    };

    let analyzed = engine
        .analyze(raw_txt(), std::slice::from_ref(&policy), &default_spec())
        .await
        .expect("analyze succeeds")
        .audit;
    let anonymized = engine
        .anonymize(
            raw_txt(),
            analyzed,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
        )
        .await
        .expect("anonymize succeeds");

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
    let body = std::str::from_utf8(&anonymized.document.bytes).expect("body is utf-8");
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
    let Some(entities) = anonymized
        .report
        .document::<Text>()
        .ok()
        .map(|part| part.entities())
    else {
        panic!("expected text body");
    };
    let authority_of = |label: &str| {
        entities
            .iter()
            .find(|e| e.label().as_str() == label)
            .and_then(|entity| {
                entity
                    .audit()
                    .applied_selection()
                    .and_then(|selection| selection.attribution.as_ref())
            })
            .and_then(|attribution| match attribution {
                Attribution::Freeform(freeform) => Some(freeform.name.to_string()),
                Attribution::Cited(_) => None,
            })
            .unwrap_or_else(|| panic!("{label} must carry a freeform redaction attribution"))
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

/// A `Predicate::LabelInScope` predicate drives the same redaction
/// path as a `TagOneOf` over the synthetic `group:<name>` tag -
/// asserts the group compilation and predicate rewrite are wired
/// end-to-end.
#[tokio::test]
async fn label_in_group_predicate_fires_on_grouped_labels() {
    let engine = engine();
    let group = LabelScope {
        name: "contact_info".into(),
        description: None,
        attribution: None,
        labels: vec![
            LabelRef::new("email_address"),
            LabelRef::new("phone_number"),
        ],
    };
    let policy = Policy {
        id: uuid::Uuid::now_v7(),
        name: "sweep".into(),
        scopes: vec![group],
        rules: vec![PolicyRule {
            id: uuid::Uuid::now_v7(),
            name: "erase-contacts".into(),
            description: None,
            attribution: None,
            dispatch: RuleDispatch::Predicated {
                predicate: Predicate::LabelInScope {
                    scope: "contact_info".to_owned(),
                },
                action: Box::new(ModalityRedactions {
                    text: Some(TextRedaction::Remove),
                    ..Default::default()
                }),
            },
        }],
        ..Policy::default()
    };

    let analyzed = engine
        .analyze(raw_txt(), std::slice::from_ref(&policy), &default_spec())
        .await
        .expect("analyze succeeds")
        .audit;
    let anonymized = engine
        .anonymize(
            raw_txt(),
            analyzed,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
        )
        .await
        .expect("anonymize succeeds");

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

/// Per-policy label scoping: a rule inside policy A cannot fire
/// on an entity whose label another policy contributed to the
/// request-wide recognition pass. Policy A lists only `email_address`;
/// its `TagOneOf { tags: ["pii"] }` rule must NOT match `phone_number`
/// entities that policy B enabled.
#[tokio::test]
async fn per_policy_label_scoping_blocks_cross_policy_tag_bleed() {
    let engine = engine();
    let policy_a = Policy {
        id: uuid::Uuid::now_v7(),
        name: "email-only".into(),
        // A TagOneOf rule names no label, so the scope is what
        // bounds which entities it can reach.
        scopes: vec![LabelScope::new(
            "scope",
            vec![LabelRef::new("email_address")],
        )],
        rules: vec![PolicyRule {
            id: uuid::Uuid::now_v7(),
            name: "erase-pii".into(),
            description: None,
            attribution: None,
            dispatch: RuleDispatch::Predicated {
                predicate: Predicate::TagOneOf {
                    tags: vec!["pii".to_owned()],
                },
                action: Box::new(ModalityRedactions {
                    text: Some(TextRedaction::Remove),
                    ..Default::default()
                }),
            },
        }],
        ..Policy::default()
    };
    let policy_b = Policy {
        id: uuid::Uuid::now_v7(),
        name: "phone-only-no-rules".into(),
        // Policy B contributes `phone_number` to the request's
        // recognition vocabulary. Without it the entity is never
        // detected and the zero-hit assertion below would pass for
        // the wrong reason.
        scopes: vec![LabelScope::new(
            "scope",
            vec![LabelRef::new("phone_number")],
        )],
        // No rules: policy B only contributes vocabulary.
        ..Policy::default()
    };

    let policies = vec![policy_a, policy_b];
    let analyzed = engine
        .analyze(raw_txt(), &policies, &default_spec())
        .await
        .expect("analyze succeeds")
        .audit;
    let anonymized = engine
        .anonymize(
            raw_txt(),
            analyzed,
            &AnonymizeRequest::new(&policies, REDACTOR),
        )
        .await
        .expect("anonymize succeeds");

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

/// Fallbacks compose across policies via a two-pass attach:
/// every policy's rules attach first, then every policy's
/// fallback. A coarse baseline policy's fallback must NOT
/// shadow a subsequent specific policy's rule on the same
/// label; the specific rule wins because it was attached
/// before the fallback in the elide rule chain.
#[tokio::test]
async fn coarse_fallback_does_not_shadow_specific_later_rule() {
    let engine = engine();
    let coarse = Policy {
        id: uuid::Uuid::now_v7(),
        name: "coarse-baseline".into(),
        // The fallback sweeps whatever this scope detects.
        scopes: vec![LabelScope::new(
            "scope",
            vec![
                LabelRef::new("email_address"),
                LabelRef::new("phone_number"),
            ],
        )],
        fallback: Some(ModalityRedactions {
            // Coarse baseline says "erase" as a catch-all.
            text: Some(TextRedaction::Remove),
            ..Default::default()
        }),
        ..Policy::default()
    };
    let specific = Policy {
        id: uuid::Uuid::now_v7(),
        name: "specific-refinement".into(),
        // Refines just email; the coarse policy keeps the rest.
        scopes: vec![LabelScope::new(
            "scope",
            vec![LabelRef::new("email_address")],
        )],
        rules: vec![PolicyRule {
            id: uuid::Uuid::now_v7(),
            name: "replace-email".into(),
            description: None,
            attribution: None,
            dispatch: RuleDispatch::Predicated {
                predicate: Predicate::LabelOneOf {
                    labels: vec![LabelRef::new("email_address")],
                },
                action: Box::new(ModalityRedactions {
                    text: Some(TextRedaction::Replace {
                        template: "[replaced-email]".to_owned(),
                    }),
                    ..Default::default()
                }),
            },
        }],
        ..Policy::default()
    };

    let policies = vec![coarse, specific];
    let analyzed = engine
        .analyze(raw_txt(), &policies, &default_spec())
        .await
        .expect("analyze succeeds")
        .audit;
    let anonymized = engine
        .anonymize(
            raw_txt(),
            analyzed,
            &AnonymizeRequest::new(&policies, REDACTOR),
        )
        .await
        .expect("anonymize succeeds");

    let body = std::str::from_utf8(&anonymized.document.bytes).expect("utf-8");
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

/// The engine rejects a rule inside policy A that references a
/// group name only policy B declares: groups are per-policy
/// namespaces (strict scoping), enforced at request-compile
/// before any redaction runs.
#[tokio::test]
async fn cross_policy_group_reference_fails_the_request() {
    let engine = engine();
    let policy_a = Policy {
        id: uuid::Uuid::now_v7(),
        name: "borrower".into(),
        // Scope carries what this policy detects.
        scopes: vec![LabelScope::new(
            "scope",
            vec![LabelRef::new("email_address")],
        )],
        // No groups declared here.
        rules: vec![PolicyRule {
            id: uuid::Uuid::now_v7(),
            name: "borrow-from-b".into(),
            description: None,
            attribution: None,
            dispatch: RuleDispatch::Predicated {
                predicate: Predicate::LabelInScope {
                    scope: "contact_info".to_owned(),
                },
                action: Box::new(ModalityRedactions {
                    text: Some(TextRedaction::Remove),
                    ..Default::default()
                }),
            },
        }],
        ..Policy::default()
    };
    let policy_b = Policy {
        id: uuid::Uuid::now_v7(),
        name: "declares-group".into(),
        scopes: vec![LabelScope::new(
            "contact_info",
            vec![LabelRef::new("email_address")],
        )],
        ..Policy::default()
    };

    // `Audit` is not `Debug` (it holds an elide `Report`), so the
    // error is matched out rather than `expect_err`ed.
    let Err(err) = engine
        .analyze(raw_txt(), &[policy_a, policy_b], &default_spec())
        .await
    else {
        panic!("policy A must not reach into policy B's groups");
    };
    let msg = err.to_string();
    assert!(
        msg.contains("contact_info"),
        "error must name the unresolved group; got: {msg}",
    );
}

/// Two scopes sharing a name make `LabelInScope` resolve one
/// labelset while `label_scope()` unions both, so recognition and
/// redaction would disagree about what the name means. Reject the
/// request instead.
#[tokio::test]
async fn duplicate_scope_names_fail_the_request() {
    let engine = engine();
    let policy = Policy {
        id: uuid::Uuid::now_v7(),
        name: "ambiguous".into(),
        scopes: vec![
            LabelScope::new("contact", vec![LabelRef::new("email_address")]),
            LabelScope::new("contact", vec![LabelRef::new("phone_number")]),
        ],
        rules: vec![PolicyRule {
            id: uuid::Uuid::now_v7(),
            name: "erase-contact".into(),
            description: None,
            attribution: None,
            dispatch: RuleDispatch::Predicated {
                predicate: Predicate::LabelInScope {
                    scope: "contact".to_owned(),
                },
                action: Box::new(ModalityRedactions {
                    text: Some(TextRedaction::Remove),
                    ..Default::default()
                }),
            },
        }],
        ..Policy::default()
    };

    let Err(err) = engine
        .analyze(raw_txt(), std::slice::from_ref(&policy), &default_spec())
        .await
    else {
        panic!("a duplicate scope name must reject the request");
    };
    let msg = err.to_string();
    assert!(msg.contains("contact"), "error must name the scope: {msg}");
    assert!(
        msg.contains("more than once"),
        "error must say why it was rejected: {msg}",
    );
}

/// A policy that redacts entirely through its fallback still cites
/// the authority its scope carries. Without this, CCPA and GDPR
/// would lose their regulatory attribution: every one of their
/// redactions runs through the fallback.
#[tokio::test]
async fn fallback_carries_the_scope_attribution() {
    let engine = engine();
    let cited = Attribution::from(
        Attribution::cited("CCPA", "Cal. Civ. Code §1798.140(v)(1)")
            .with_rationale("personal information"),
    );
    let policy = Policy {
        id: uuid::Uuid::now_v7(),
        name: "sweep-everything".into(),
        scopes: vec![
            LabelScope::new("pi", vec![LabelRef::new("email_address")])
                .with_attribution(cited.clone()),
        ],
        fallback: Some(ModalityRedactions {
            text: Some(TextRedaction::Remove),
            ..Default::default()
        }),
        ..Policy::default()
    };

    let analyzed = engine
        .analyze(raw_txt(), std::slice::from_ref(&policy), &default_spec())
        .await
        .expect("analyze succeeds")
        .audit;
    let anonymized = engine
        .anonymize(
            raw_txt(),
            analyzed,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
        )
        .await
        .expect("anonymize succeeds");

    let Some(entities) = anonymized
        .report
        .document::<Text>()
        .ok()
        .map(|part| part.entities())
    else {
        panic!("expected text body");
    };
    let attribution = entities
        .iter()
        .find(|e| e.label().as_str() == "email_address")
        .and_then(|entity| {
            entity
                .audit()
                .applied_selection()
                .and_then(|selection| selection.attribution.as_ref())
        })
        .expect("the fallback must stamp an attribution");
    assert_eq!(
        *attribution, cited,
        "fallback must cite the scope's authority, not a generic label",
    );
}

/// A cited scope beside an uncited one is ambiguous: stamping the
/// citation on entities from the uncited scope would attribute a
/// redaction to an authority that does not cover it. The fallback
/// falls back to the policy's own name instead.
#[tokio::test]
async fn mixed_scope_attribution_does_not_borrow_a_citation() {
    let engine = engine();
    let policy = Policy {
        id: uuid::Uuid::now_v7(),
        name: "half-cited".into(),
        scopes: vec![
            LabelScope::new("cited", vec![LabelRef::new("email_address")]).with_attribution(
                Attribution::from(
                    Attribution::cited("CCPA", "Cal. Civ. Code §1798.140(v)(1)")
                        .with_rationale("personal information"),
                ),
            ),
            // No attribution: `phone_number` answers to nothing the
            // policy declared.
            LabelScope::new("uncited", vec![LabelRef::new("phone_number")]),
        ],
        fallback: Some(ModalityRedactions {
            text: Some(TextRedaction::Remove),
            ..Default::default()
        }),
        ..Policy::default()
    };

    let analyzed = engine
        .analyze(raw_txt(), std::slice::from_ref(&policy), &default_spec())
        .await
        .expect("analyze succeeds")
        .audit;
    let anonymized = engine
        .anonymize(
            raw_txt(),
            analyzed,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
        )
        .await
        .expect("anonymize succeeds");

    let Some(entities) = anonymized
        .report
        .document::<Text>()
        .ok()
        .map(|part| part.entities())
    else {
        panic!("expected text body");
    };
    let attribution = entities
        .iter()
        .find(|e| e.label().as_str() == "phone_number")
        .and_then(|entity| {
            entity
                .audit()
                .applied_selection()
                .and_then(|selection| selection.attribution.as_ref())
        })
        .expect("the fallback must stamp an attribution");
    assert!(
        matches!(attribution, Attribution::Freeform(f) if f.name == "half-cited"),
        "a mixed-attribution policy must not borrow one scope's citation, got: {:?}",
        attribution,
    );
}

/// A scope with no labels contributes nothing to detection, and a
/// rule matches an entity only when the scope contains its label,
/// so the policy's operators match nothing — while another
/// policy's labels still reach it as entities it cannot act on.
/// The request used to succeed, handing back a document that
/// looked processed.
///
/// The empty-scoped policy rides alongside one that names a label,
/// so the request-level "no labels at all" check cannot be what
/// rejects it.
#[tokio::test]
async fn a_policy_scoping_no_labels_is_rejected() {
    let engine = engine();
    let detects = Policy {
        id: uuid::Uuid::now_v7(),
        name: "detects".into(),
        scopes: vec![LabelScope::new(
            "contact",
            vec![LabelRef::new("email_address")],
        )],
        ..Policy::default()
    };
    let empty_scope_id = uuid::Uuid::now_v7();
    let policy = Policy {
        id: empty_scope_id,
        name: "empty-scope".into(),
        scopes: vec![LabelScope::new("everything", Vec::new())],
        fallback: Some(ModalityRedactions::textual(TextRedaction::Remove)),
        ..Policy::default()
    };

    let Err(err) = engine
        .analyze(raw_txt(), &[detects, policy], &default_spec())
        .await
    else {
        panic!("a policy that can redact nothing it detects must be rejected");
    };
    assert_eq!(err.kind(), ErrorKind::Configuration, "{err}");
    assert!(
        err.to_string().contains(&empty_scope_id.to_string()),
        "the error names the offending policy, not the request: {err}",
    );
}

/// The counterpart: a policy with no scopes *at all* says nothing
/// about coverage and stays legal, as does one that redacts
/// nothing. Only "declares scopes, names no labels, and carries an
/// operator" is incoherent.
///
/// Each shape rides alongside a policy that does name a label:
/// a request naming no labels at all is rejected separately, and
/// pairing them keeps that from masking the shape under test.
#[tokio::test]
async fn a_policy_with_no_scopes_or_no_operators_is_fine() {
    let engine = engine();
    let detects = Policy {
        id: uuid::Uuid::now_v7(),
        name: "detects".into(),
        scopes: vec![LabelScope::new(
            "contact",
            vec![LabelRef::new("email_address")],
        )],
        ..Policy::default()
    };

    let no_scopes = Policy {
        id: uuid::Uuid::now_v7(),
        name: "no-scopes".into(),
        fallback: Some(ModalityRedactions::textual(TextRedaction::Remove)),
        ..Policy::default()
    };
    engine
        .analyze(raw_txt(), &[detects.clone(), no_scopes], &default_spec())
        .await
        .expect("absent scopes say nothing about coverage");

    let no_operators = Policy {
        id: uuid::Uuid::now_v7(),
        name: "no-operators".into(),
        scopes: vec![LabelScope::new("everything", Vec::new())],
        ..Policy::default()
    };
    engine
        .analyze(raw_txt(), &[detects, no_operators], &default_spec())
        .await
        .expect("a policy that redacts nothing is a legitimate no-op");
}

/// A request that names no labels anywhere can only ever return an
/// empty report, since elide reads an empty catalog as a request
/// for no entity types. It is refused rather than answered with a
/// clean empty result a caller cannot distinguish from a clean
/// document.
#[tokio::test]
async fn a_request_naming_no_labels_is_rejected() {
    let engine = engine();

    let Err(err) = engine.analyze(raw_txt(), &[], &default_spec()).await else {
        panic!("a request that can detect nothing must be rejected");
    };
    assert_eq!(err.kind(), ErrorKind::Configuration, "{err}");
    assert!(
        err.to_string().contains("no labels to detect"),
        "the error says what is missing: {err}",
    );
}

/// A custom label is only vocabulary; a matcher is what finds it.
/// Both arms reach the document: a regex over the text, and a
/// literal term list.
#[tokio::test]
async fn a_custom_matcher_detects_and_redacts_its_label() {
    async fn redact(on: MatchOn, text: &'static str) -> String {
        let engine = engine();
        // The request introduces the label and how to find it; the
        // policy only says what happens to it once found.
        let policy = Policy {
            name: "custom".into(),
            scopes: vec![LabelScope::new(
                "internal",
                vec![LabelRef::new("employee_id")],
            )],
            fallback: Some(ModalityRedactions::textual(TextRedaction::Remove)),
            ..Policy::default()
        };
        let request = default_spec().with_recognition([Recognition {
            custom: vec![Label::new("employee_id", "Employee ID")],
            matchers: vec![CustomMatcher {
                label: LabelRef::new("employee_id"),
                name: "employee-id".into(),
                confidence: Confidence::clamped(0.6),
                match_on: on,
            }],
        }]);
        let document = || Document::new("sample.txt", Bytes::from_static(text.as_bytes()));
        let audit = engine
            .analyze(document(), std::slice::from_ref(&policy), &request)
            .await
            .expect("analyze")
            .audit;
        let outcome = engine
            .anonymize(
                document(),
                audit,
                &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
            )
            .await
            .expect("anonymize");
        String::from_utf8_lossy(&outcome.document.bytes).into_owned()
    }

    let by_pattern = redact(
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

    let by_group = redact(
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

    let by_terms = redact(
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
/// silently-dropped matcher would leave the caller believing their
/// label is detected while nothing looks for it.
#[tokio::test]
async fn a_matcher_the_engine_cannot_honour_is_refused() {
    async fn refuse(matchers: Vec<CustomMatcher>) -> ErrorKind {
        let policy = Policy {
            name: "custom".into(),
            scopes: vec![LabelScope::new(
                "internal",
                vec![LabelRef::new("employee_id")],
            )],
            ..Policy::default()
        };
        let request = default_spec().with_recognition([Recognition {
            custom: vec![Label::new("employee_id", "Employee ID")],
            matchers,
        }]);
        let Err(err) = engine()
            .analyze(raw_txt(), std::slice::from_ref(&policy), &request)
            .await
        else {
            panic!("a matcher the engine cannot honour must be refused");
        };
        err.kind()
    }

    let named = |on| CustomMatcher {
        label: LabelRef::new("employee_id"),
        name: "employee-id".into(),
        confidence: Confidence::clamped(0.6),
        match_on: on,
    };

    for broken in [
        MatchOn::Pattern {
            pattern: "([unclosed".to_owned(),
        },
        MatchOn::Terms { terms: Vec::new() },
    ] {
        assert_eq!(refuse(vec![named(broken)]).await, ErrorKind::Configuration);
    }
}

/// The request's vocabulary is recorded onto the audit, so a
/// stateless host that persists one and comes back still redacts
/// its custom labels.
///
/// Without it, anonymize compiles a catalog that has never heard
/// of the label: the entity is detected, nothing matches it, and
/// the document comes back with the finding intact under a clean
/// `Ok` — the failure this recording exists to prevent.
#[tokio::test]
async fn the_vocabulary_survives_an_audit_round_trip() {
    let engine = engine();
    let policy = Policy {
        name: "custom".into(),
        scopes: vec![LabelScope::new(
            "internal",
            vec![LabelRef::new("employee_id")],
        )],
        fallback: Some(ModalityRedactions::textual(TextRedaction::Remove)),
        ..Policy::default()
    };
    let request = default_spec().with_recognition([Recognition {
        custom: vec![Label::new("employee_id", "Employee ID")],
        matchers: vec![CustomMatcher {
            label: LabelRef::new("employee_id"),
            name: "employee-id".into(),
            confidence: Confidence::clamped(0.6),
            match_on: MatchOn::Pattern {
                pattern: r"EMP-\d{4}".to_owned(),
            },
        }],
    }]);
    let document = || {
        Document::new(
            "sample.txt",
            Bytes::from_static(b"Employee EMP-4471 filed."),
        )
    };

    let audit = engine
        .analyze(document(), std::slice::from_ref(&policy), &request)
        .await
        .expect("analyze")
        .audit;

    // The round trip a stateless host makes between the two passes.
    let json = serde_json::to_string(&audit).expect("audit serializes");
    let mut de = serde_json::Deserializer::from_str(&json);
    let restored = Audit::restore(&audit.digest(), &mut de).expect("audit deserializes");
    assert!(
        !restored.recognition.is_empty(),
        "the vocabulary rides along with the audit",
    );

    let outcome = engine
        .anonymize(
            document(),
            restored,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
        )
        .await
        .expect("anonymize");
    let text = String::from_utf8_lossy(&outcome.document.bytes);
    assert!(
        !text.contains("EMP-4471"),
        "the custom label still redacts after the round trip: {text}",
    );
}

/// An audit whose vocabulary is gone is refused rather than
/// anonymized against a catalog that cannot resolve its labels.
///
/// Twice over. Dropped on the wire, the audit no longer matches its
/// digest and is refused as it is read back. Dropped from an audit
/// held in memory, `compile_catalog` rejects the policy's scope
/// naming a label it cannot resolve. Pinned because the alternative
/// is the silent one — redacting nothing and reporting success.
#[tokio::test]
async fn an_audit_without_its_vocabulary_is_refused() {
    let engine = engine();
    let policy = Policy {
        name: "custom".into(),
        scopes: vec![LabelScope::new(
            "internal",
            vec![LabelRef::new("employee_id")],
        )],
        fallback: Some(ModalityRedactions::textual(TextRedaction::Remove)),
        ..Policy::default()
    };
    let request = default_spec().with_recognition([Recognition {
        custom: vec![Label::new("employee_id", "Employee ID")],
        matchers: vec![CustomMatcher {
            label: LabelRef::new("employee_id"),
            name: "employee-id".into(),
            confidence: Confidence::clamped(0.6),
            match_on: MatchOn::Pattern {
                pattern: r"EMP-\d{4}".to_owned(),
            },
        }],
    }]);
    let document = || {
        Document::new(
            "sample.txt",
            Bytes::from_static(b"Employee EMP-4471 filed."),
        )
    };

    let audit = engine
        .analyze(document(), std::slice::from_ref(&policy), &request)
        .await
        .expect("analyze")
        .audit;

    // Strip the vocabulary on the wire: the digest catches it.
    let mut wire = serde_json::to_value(&audit).expect("audit serializes");
    wire.as_object_mut()
        .expect("an audit is a JSON object")
        .remove("recognition");
    let stripped = serde_json::to_string(&wire).expect("re-serializes");
    let mut de = serde_json::Deserializer::from_str(&stripped);
    let Err(err) = Audit::restore(&audit.digest(), &mut de) else {
        panic!("an audit stripped of its vocabulary must not read back");
    };
    assert_eq!(err.kind(), ErrorKind::Integrity, "{err}");

    // Strip it in memory: the catalog cannot resolve the label.
    let mut stripped = audit;
    stripped.recognition.clear();
    let Err(err) = engine
        .anonymize(
            document(),
            stripped,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
        )
        .await
    else {
        panic!("anonymizing without the vocabulary must not report success");
    };
    assert_eq!(err.kind(), ErrorKind::Configuration, "{err}");
    assert!(
        err.to_string().contains("employee_id"),
        "the error names the label it cannot resolve: {err}",
    );
}

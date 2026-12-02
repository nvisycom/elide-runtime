//! Rate limiting reaching the backend decorator stack.
//!
//! The config knob is tested in `elide-runtime-deployment`; what matters
//! here is that a configured limit compiles into a working
//! analyzer, and that an unlimited component still compiles through
//! the same path.

use elide::ErrorKind;
use elide::entity::LabelRef;
use elide_runtime_governance::policy::{LabelScope, Policy};
use elide_runtime_provider::deployment::RateLimit;
use elide_runtime_provider::{
    Availability, Component, ComponentSelection, Deployment, DocumentContext, Enrichers,
    NerBackend, Pass, Provider, Recognizers,
};

/// A policy naming one label, so compilation reaches the backend
/// wiring rather than stopping at "nothing to detect".
fn a_policy() -> Policy {
    Policy {
        id: uuid::Uuid::now_v7(),
        name: "detect-email".into(),
        scopes: vec![LabelScope::new(
            "contact",
            vec![LabelRef::new("email_address")],
        )],
        ..Policy::default()
    }
}

/// Compile an analyzer over one mock NER component carrying
/// `rate_limit`.
fn compile_with(rate_limit: Option<RateLimit>) -> Result<(), (ErrorKind, String)> {
    let mut component = Component::new("limited", NerBackend::Mock);
    if let Some(limit) = rate_limit {
        component = component.with_rate_limit(limit);
    }
    let deployment = Deployment::try_from_parts(
        Recognizers {
            ner: vec![component],
            ..Recognizers::default()
        },
        Enrichers::default(),
        Availability::All,
    )
    .expect("the lineup is valid");
    let provider = Provider::new(deployment);

    provider
        .analyze_orchestrator(
            &Pass {
                policies: &[a_policy()],
                context: &DocumentContext::default(),
                recognition: &[],
                correlation_id: uuid::Uuid::now_v7(),
            },
            &ComponentSelection::new(),
        )
        .map(|_| ())
        .map_err(|err| (err.kind(), err.to_string()))
}

/// A component with no limit compiles. It goes through the same
/// decorator stack as a limited one — the limiters are set wide
/// enough never to block — so there is one concrete backend type
/// per kind rather than two code paths.
#[test]
fn an_unlimited_component_compiles() {
    compile_with(None).expect("compiles");
}

/// A configured limit compiles into the stack. The decorators panic
/// on a zero rate, so reaching this point at all proves the
/// validated values are what got through.
#[test]
fn a_configured_limit_compiles_into_the_stack() {
    compile_with(Some(RateLimit {
        requests: 60,
        interval_seconds: 60,
        burst: Some(10),
        max_concurrent: Some(4),
        max_batch_size: Some(32),
    }))
    .expect("compiles");
}

/// A limit of one call per hour still compiles: the stack is built
/// at compile time and the bucket starts full, so construction does
/// not block on the rate.
#[test]
fn a_severe_limit_still_compiles() {
    compile_with(Some(RateLimit {
        requests: 1,
        interval_seconds: 3600,
        burst: None,
        max_concurrent: Some(1),
        // One request per window, so every batch is split to single calls:
        // the narrowest chunking the stack can be asked for.
        max_batch_size: Some(1),
    }))
    .expect("compiles");
}

/// An unvalidated deployment is refused when the provider is
/// built, not when a request arrives.
///
/// Deserializing a `Deployment` through serde directly skips
/// validation — that is documented, and the reason `validate` is
/// public. Regression: `Provider::new` accepted such a value and
/// built fine, then panicked from inside `RateLimited::new` at
/// request compile, far from the configuration at fault.
#[test]
#[should_panic(expected = "invalid deployment")]
fn an_unvalidated_deployment_is_refused_at_construction() {
    let json = r#"{
        "recognizers": {"ner": [{
            "name": "n", "kind": "mock", "rate_limit": {"requests": 0}
        }]},
        "enrichers": {},
        "availability": "all"
    }"#;
    let deployment: Deployment =
        serde_json::from_str(json).expect("serde deserializes without validating");

    // Panics: the rate limit would never admit a call.
    let _ = Provider::new(deployment);
}

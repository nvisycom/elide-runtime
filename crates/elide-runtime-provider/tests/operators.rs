//! A policy whose operator elide refuses is rejected when the request compiles,
//! naming the policy, rather than redacting with an operator that would leave
//! the region readable.

use elide::entity::LabelRef;
use elide_runtime_governance::policy::{LabelScope, Policy};
use elide_runtime_governance::redaction::{AudioRedaction, Fallback, ImageRedaction};
use elide_runtime_provider::deployment::Deployment;
use elide_runtime_provider::{DocumentContext, Pass, Provider};
use uuid::Uuid;

/// A policy redacting every face it scopes with `fallback`.
fn policy(fallback: Fallback) -> Policy {
    Policy::new(Uuid::now_v7(), "media", fallback)
        .with_scopes(vec![LabelScope::new("faces", [LabelRef::new("face")])])
}

/// The error compiling `policy` for anonymize raises.
fn compile_error(policy: &Policy) -> String {
    Provider::new(Deployment::default())
        .anonymize_orchestrator(
            &Pass::new(
                std::slice::from_ref(policy),
                &DocumentContext::default(),
                &[],
                Uuid::now_v7(),
            )
            .expect("the pass compiles"),
            &Default::default(),
            None,
        )
        .err()
        .expect("the operator is refused")
        .to_string()
}

#[test]
fn a_blur_too_light_to_hide_anything_is_refused() {
    let policy = policy(Fallback {
        image: ImageRedaction::Blur { sigma: 0.5 },
        ..Fallback::default()
    });
    let err = compile_error(&policy);
    assert!(
        err.contains(&policy.id.to_string()),
        "names the policy: {err}"
    );
}

#[test]
fn a_one_pixel_mosaic_is_refused() {
    let policy = policy(Fallback {
        image: ImageRedaction::Pixelate { block_size: 1 },
        ..Fallback::default()
    });
    let err = compile_error(&policy);
    assert!(
        err.contains(&policy.id.to_string()),
        "names the policy: {err}"
    );
}

#[test]
fn a_beep_with_no_audible_frequency_is_refused() {
    let beep: AudioRedaction =
        serde_json::from_str(r#"{"kind": "beep", "hz": 0.0}"#).expect("a beep spec");
    let policy = policy(Fallback {
        audio: beep,
        ..Fallback::default()
    });
    let err = compile_error(&policy);
    assert!(
        err.contains(&policy.id.to_string()),
        "names the policy: {err}"
    );
}

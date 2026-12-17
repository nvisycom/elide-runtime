//! Language-detection configuration reaching the enricher.
//!
//! A deployment may narrow language detection to a candidate set. What matters
//! here is that a configured set is honoured and a malformed one is refused
//! rather than silently ignored.

use elide::ErrorKind;
use elide::entity::LabelRef;
use elide::primitive::LanguageTag;
use elide_runtime_governance::policy::{LabelScope, Policy};
use elide_runtime_governance::redaction::Fallback;
use elide_runtime_provider::deployment::component::{Availability, Enrichers, Recognizers};
use elide_runtime_provider::deployment::{Deployment, Lingua};
use elide_runtime_provider::{DocumentContext, Pass, Provider};

/// A policy naming one label, so compilation gets past the "nothing to detect"
/// check and reaches the enricher wiring.
fn a_policy() -> Policy {
    Policy::new(uuid::Uuid::now_v7(), "detect-email", Fallback::default()).with_scopes(vec![
        LabelScope::new("contact", vec![LabelRef::new("email_address")]),
    ])
}

/// Compiling an analyzer is what consults the lingua config, so these resolve a
/// request against a provider and read the outcome.
fn compile_with(lingua: Lingua) -> Result<(), (ErrorKind, String)> {
    let deployment = Deployment::try_from_parts(
        Recognizers::default(),
        Enrichers {
            lingua,
            ..Enrichers::default()
        },
        Availability::All,
    )
    .expect("the lineups are valid");
    let provider = Provider::new(deployment);

    provider
        .analyze_orchestrator(
            &Pass::new(
                &[a_policy()],
                &DocumentContext::default(),
                &[],
                uuid::Uuid::now_v7(),
            )
            .expect("the pass compiles"),
            &Default::default(),
        )
        .map(|_| ())
        .map_err(|err| (err.kind(), err.to_string()))
}

/// A deployment that configures no candidates compiles, and leaves detection
/// unrestricted — the behavior every build had before the knob existed.
#[test]
fn an_unconfigured_deployment_leaves_detection_unrestricted() {
    let lingua = Lingua::default();
    assert!(lingua.is_unrestricted(), "the default narrows nothing");
    compile_with(lingua).expect("compiles");
}

/// Valid BCP-47 tags reach the enricher. This is the capability the knob exists
/// for: a deployment that knows its corpus is English and Spanish narrows
/// detection to those two.
#[test]
fn configured_candidates_compile_into_the_enricher() {
    compile_with(Lingua {
        candidates: ["en", "es"]
            .map(|tag| LanguageTag::parse(tag).expect("a valid tag"))
            .to_vec(),
    })
    .expect("a two-language deployment compiles");
}

/// A tag that is not valid BCP-47 fails when the deployment is built, naming
/// the field.
///
/// At load rather than at request compile: a typo'd tag is a configuration
/// fault, and a deployment that accepted one would start, serve requests, and
/// fail each one that reached the text analyzer — reporting a problem in the
/// document's pipeline for something wrong in a file read at startup.
///
/// Silently dropping it would be worse still: detection would narrow to the
/// tags that happened to parse, or to none, and report success — which reads
/// exactly like a document in an undetected language.
#[test]
fn a_malformed_tag_is_refused_when_the_deployment_is_built() {
    // `Lingua` holds parsed tags, so only text can carry a bad one:
    // the builder's candidates, or a document being read.
    let result = Deployment::builder()
        .languages(["en", "not a language"])
        .build();

    let err = elide_runtime_core::expect_err!(result, "a malformed language tag must be refused");
    let message = err.to_string();
    assert!(
        message.contains("enrichers.lingua.candidates"),
        "the message must name the deployment field an operator has to fix: {message}",
    );
    assert!(
        message.contains("not a language"),
        "and the offending tag: {message}",
    );
}

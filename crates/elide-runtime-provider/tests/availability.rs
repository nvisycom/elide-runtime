//! A request's enricher lineup must settle to one component.
//!
//! How availability and selection resolve a lineup is the deployment's
//! `Resolver`, tested there. What this pins is the provider's side: compiling a
//! request whose selection leaves two OCR engines is refused, naming both,
//! rather than one picked for it.

use elide::ErrorKind;
use elide::entity::LabelRef;
use elide_runtime_governance::policy::{LabelScope, Policy};
use elide_runtime_governance::redaction::Fallback;
use elide_runtime_provider::deployment::Deployment;
use elide_runtime_provider::deployment::component::{
    Availability, Component, ComponentKeys, ComponentSelection, Enrichers, OcrBackend, Recognizers,
};
use elide_runtime_provider::{Pass, Provider};

fn ocr(name: &str, tags: &[&str]) -> Component<OcrBackend> {
    Component::new(name, OcrBackend::Mock).with_tags(tags.iter().copied())
}

#[test]
fn a_request_leaving_two_enrichers_is_refused_at_compile() {
    let deployment = Deployment::try_from_parts(
        Recognizers::default(),
        Enrichers {
            ocr: vec![
                ocr("fast-ocr", &["fast"]),
                ocr("accurate-ocr", &["accurate"]),
                ocr("handwriting-ocr", &["accurate", "handwriting"]),
            ],
            ..Enrichers::default()
        },
        Availability::All,
    )
    .expect("three distinctly-named components are a valid lineup");
    let provider = Provider::new(deployment);

    // A policy naming something to find: the empty-catalog guard
    // refuses first otherwise, and would mask this.
    let policy = Policy::new(uuid::Uuid::now_v7(), "detect", Fallback::default())
        .with_scopes([LabelScope::new("contact", [LabelRef::new("email_address")])]);
    let selection = ComponentSelection::new().with_only(ComponentKeys::one("accurate"));
    let err = elide_runtime_core::expect_err!(
        provider.analyze_orchestrator(
            &Pass::new(
                std::slice::from_ref(&policy),
                &Default::default(),
                &[],
                uuid::Uuid::now_v7()
            )
            .expect("the pass compiles"),
            &selection,
        ),
        "two resolved enrichers must be refused",
    );
    assert_eq!(err.kind(), ErrorKind::Configuration);
    let message = err.to_string();
    assert!(
        message.contains("accurate-ocr") && message.contains("handwriting-ocr"),
        "the error must name the candidates to narrow between; got: {message}",
    );
}

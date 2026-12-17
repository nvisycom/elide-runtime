//! Backends whose client must be built before a request arrives.
//!
//! Google Document AI's client builder is `async`, and the per-request
//! orchestrator compile is not, so its client is built once by
//! `Provider::try_new`. What matters is that a provider built the synchronous
//! way *refuses* such a deployment rather than quietly running without the
//! enricher: a document that silently got no OCR reads exactly like one whose
//! images hold no text.

#![cfg(feature = "google-document-ai")]

use elide::ErrorKind;
use elide::entity::LabelRef;
use elide_runtime_governance::policy::{LabelScope, Policy};
use elide_runtime_governance::redaction::Fallback;
use elide_runtime_provider::deployment::Deployment;
use elide_runtime_provider::deployment::component::{
    Availability, Component, ComponentSelection, Enrichers, OcrBackend, Recognizers,
};
use elide_runtime_provider::{DocumentContext, Pass, Provider};

/// A policy naming one label, so compilation reaches the enricher wiring rather
/// than stopping at "nothing to detect".
fn a_policy() -> Policy {
    Policy::new(uuid::Uuid::now_v7(), "detect-email", Fallback::default()).with_scopes(vec![
        LabelScope::new("contact", vec![LabelRef::new("email_address")]),
    ])
}

/// A deployment naming Document AI.
fn deployment() -> Deployment {
    Deployment::try_from_parts(
        Recognizers::default(),
        Enrichers {
            ocr: vec![Component::new(
                "gcp-ocr",
                OcrBackend::GoogleDocumentAi {
                    processor: "projects/p/locations/eu/processors/abc".to_owned(),
                    endpoint: None,
                },
            )],
            ..Enrichers::default()
        },
        Availability::All,
    )
    .expect("one component is a valid lineup")
}

/// Built synchronously, the deployment compiles no analyzer: the client was
/// never awaited, and running without the enricher the deployment asked for
/// would be a silent downgrade.
#[test]
fn the_sync_constructor_refuses_rather_than_skipping() {
    let provider = Provider::new(deployment());

    let result = provider.analyze_orchestrator(
        &Pass::new(
            &[a_policy()],
            &DocumentContext::default(),
            &[],
            uuid::Uuid::now_v7(),
        )
        .expect("the pass compiles"),
        &ComponentSelection::new(),
    );
    let err = elide_runtime_core::expect_err!(
        result,
        "must refuse: the Document AI client cannot exist yet"
    );

    assert_eq!(err.kind(), ErrorKind::Configuration);
    let message = err.to_string();
    assert!(
        message.contains("gcp-ocr"),
        "the message must name the component: {message}",
    );
    assert!(
        message.contains("try_new"),
        "and say how to fix it: {message}",
    );
}

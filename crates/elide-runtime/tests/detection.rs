//! How overlapping findings settle before a reviewer sees them.

mod support;

use support::{analyze, doc, engine, scoped};

/// The labels `text` is found as under a catalog of `labels`.
async fn found(text: &'static str, labels: &[&str]) -> Vec<String> {
    let engine = engine();
    let policy = scoped("detection", "found", labels);
    let pending = analyze(
        &engine,
        doc("note.txt", text.as_bytes()),
        std::slice::from_ref(&policy),
    )
    .await;
    pending
        .report
        .parts()
        .entities()
        .map(|found| found.entity())
        .filter(|entity| !entity.is_dropped())
        .map(|entity| entity.label().as_str().to_owned())
        .collect()
}

#[tokio::test]
async fn a_nationality_inside_a_currency_s_name_is_part_of_the_name() {
    let labels = found("Paid in British Pound (GBP).", &["currency", "nationality"]).await;
    assert!(
        !labels.iter().any(|label| label == "nationality"),
        "`British` is the currency's, not a nationality: {labels:?}"
    );
    assert!(labels.iter().any(|label| label == "currency"), "{labels:?}");
}

#[tokio::test]
async fn a_nationality_alone_is_still_one() {
    let labels = found("She is British.", &["currency", "nationality"]).await;
    assert_eq!(labels, ["nationality"]);
}

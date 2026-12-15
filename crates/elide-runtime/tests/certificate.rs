//! The certificate anonymize issues: it names the file it read and the one it
//! wrote, the policies it ran under, and the applied report it was read from,
//! and anonymize refuses a file other than the one analyzed.

mod support;

use bytes::Bytes;
use elide::ErrorKind;
use elide::entity::LabelRef;
use elide_runtime::file::{Salt, Sha256};
use elide_runtime::provider::RequestContext;
use elide_runtime::{AnonymizeRequest, AnonymizedDocument};
use elide_runtime_certificate::{
    Certificate, DecisionKind, Disclosure, HistoryEvent, Letterhead, Logo, PolicyRecord,
};
use elide_runtime_governance::policy::Policy;
use elide_runtime_governance::redaction::{ModalityRedactions, TextRedaction};

use self::support::{
    REDACTOR, REVIEWER, SAMPLE_NAME, SAMPLE_TXT, analyze_with, assert_err, doc, engine, expect_err,
    removing, sample, scoped, suppress, write_artefact,
};

/// Remove every email address and phone number.
fn policy() -> Policy {
    removing(scoped(
        "remove-contacts",
        "contact",
        &["email_address", "phone_number"],
    ))
}

/// A request asserting a purpose, so the certificate has something of the
/// caller's to carry.
fn request() -> RequestContext {
    let mut request = RequestContext::new();
    request.context.metadata.purpose = Some("records-request".into());
    request
}

async fn anonymize(policy: &Policy) -> AnonymizedDocument {
    anonymize_sealed(policy).await.0
}

/// Anonymize under `policy`, with the salt the pending report sealed the
/// certificate's source digest with.
async fn anonymize_sealed(policy: &Policy) -> (AnonymizedDocument, Salt) {
    let engine = engine();
    let policies = std::slice::from_ref(policy);
    let pending = analyze_with(&engine, sample(), policies, &request()).await;
    let salt = pending.source.salt;
    let anonymized = support::anonymize(&engine, sample(), pending, policies, REDACTOR).await;
    (anonymized, salt)
}

#[tokio::test]
async fn a_certificate_names_the_files_the_policies_and_the_report() {
    let policy = policy();
    let (anonymized, salt) = anonymize_sealed(&policy).await;
    let certificate = &anonymized.certificate;

    // The output by a digest anyone can recompute with `sha256sum`;
    // the original by one sealed with the pending report's salt, which its
    // recipient cannot check a guessed withheld value against.
    let document = &certificate.document;
    assert_eq!(document.name, SAMPLE_NAME);
    assert_eq!(document.output, Sha256::of(&anonymized.document.bytes));
    assert_eq!(document.sealed, salt.seal(SAMPLE_TXT));
    assert_ne!(
        document.sealed,
        Sha256::of(SAMPLE_TXT),
        "the certificate carries no plain digest of the original",
    );

    // The policy, by a digest of what ran rather than its id alone.
    let [record] = certificate.policies.as_slice() else {
        panic!("one policy ran: {:?}", certificate.policies);
    };
    assert_eq!(record.id, policy.id);
    assert_eq!(record.name, policy.name);
    assert_eq!(record.digest, PolicyRecord::of(&policy).digest,);

    // Who ran it, and when it was issued: after the redaction it
    // certifies.
    assert_eq!(certificate.redacted_by, REDACTOR);
    let redacted_at = certificate
        .redacted_at
        .expect("the sample had findings to redact");
    assert!(certificate.issued_at >= redacted_at);

    // What the caller asserted, carried from analyze.
    assert_eq!(
        certificate.context.metadata.purpose.as_deref(),
        Some("records-request"),
    );

    // The applied report it was read from, and what it withheld.
    assert_eq!(certificate.report.id, anonymized.report.id());
    assert_eq!(certificate.report.digest, anonymized.report.digest());
    assert!(
        !certificate.withheld.is_empty(),
        "the sample's contacts are withheld",
    );

    // Each label it names, by the name the request's catalog gives it.
    let email = LabelRef::from("email_address");
    assert_eq!(certificate.label_name(&email), "email address");
}

#[tokio::test]
async fn a_certificate_reads_back_from_json() {
    let anonymized = anonymize(&policy()).await;
    let json = serde_json::to_string_pretty(&anonymized.certificate).expect("serializes");
    write_artefact("sample", "certificate.json", json.as_bytes());

    let read: Certificate = serde_json::from_str(&json).expect("reads back");
    assert_eq!(
        serde_json::to_string_pretty(&read).expect("serializes"),
        json,
        "a certificate read back writes the same JSON",
    );
}

#[tokio::test]
async fn a_certificate_carries_no_withheld_value() {
    let anonymized = anonymize(&policy()).await;
    let json = serde_json::to_string(&anonymized.certificate).expect("serializes");
    for value in [
        "jane.doe@example.com",
        "+1-415-555-0142",
        "office@example.com",
        "+1-415-555-0199",
    ] {
        assert!(!json.contains(value), "{value} leaked into {json}");
    }
}

#[tokio::test]
async fn a_certificate_carries_no_plain_digest_of_the_original() {
    let (anonymized, salt) = anonymize_sealed(&policy()).await;
    let json = serde_json::to_string(&anonymized.certificate).expect("serializes");
    assert!(
        !json.contains(&Sha256::of(SAMPLE_TXT).to_string()),
        "the original's plain digest would confirm a guess at a withheld value",
    );
    assert!(json.contains(&salt.seal(SAMPLE_TXT).to_string()));
}

#[tokio::test]
async fn a_certificate_records_a_reviewer_s_suppression() {
    let engine = engine();
    let policy = policy();
    let policies = std::slice::from_ref(&policy);
    let mut pending = analyze_with(&engine, sample(), policies, &request()).await;
    let email = LabelRef::from("email_address");
    let id = pending
        .report
        .parts()
        .entities()
        .map(|found| found.entity())
        .find(|entity| *entity.label() == email)
        .expect("the sample holds an email address")
        .id();
    suppress(&mut pending, id, Some("a public contact"));
    let certificate = support::anonymize(&engine, sample(), pending, policies, REDACTOR)
        .await
        .certificate;

    let disclosed = certificate
        .disclosed
        .iter()
        .find(|item| item.finding.id == id)
        .expect("the suppressed address is disclosed");
    assert_eq!(disclosed.why, Disclosure::Suppressed);
    assert!(
        certificate
            .withheld
            .iter()
            .all(|item| item.finding.id != id),
        "and not withheld",
    );
    let [decision] = certificate.decisions.as_slice() else {
        panic!("one decision: {:?}", certificate.decisions);
    };
    assert_eq!(decision.id, id);
    assert_eq!(decision.by, REVIEWER);
    assert_eq!(decision.kind, DecisionKind::Suppress);
    assert!(decision.reason.is_some(), "the reason is carried");
}

#[test]
fn a_policy_digest_follows_its_content_not_its_id() {
    let policy = policy();
    let digest = |policy: &Policy| PolicyRecord::of(policy).digest;

    assert_eq!(digest(&policy), digest(&policy.clone()));

    // An edit keeps the id, as a resubmitted policy does, and
    // changes the digest: the id alone cannot say which version ran.
    let edited = Policy {
        fallback: Some(ModalityRedactions {
            text: Some(TextRedaction::Replace {
                template: "[contact]".into(),
            }),
            ..Default::default()
        }),
        ..policy.clone()
    };
    assert_eq!(edited.id, policy.id);
    assert_ne!(digest(&edited), digest(&policy));
}

#[tokio::test]
async fn anonymize_refuses_a_different_file_under_the_analyzed_name() {
    // Same name, other bytes: the report's offsets would land on
    // different content, redacting the wrong spans.
    let engine = engine();
    let policy = policy();
    let pending = analyze_with(&engine, sample(), std::slice::from_ref(&policy), &request()).await;
    let edited = doc(SAMPLE_NAME, b"Email someone@example.org instead.");

    assert_err!(
        engine
            .anonymize(
                edited,
                pending,
                &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
            )
            .await,
        ErrorKind::Configuration,
        "not the file this pending report was analyzed from",
        "a file other than the one analyzed must be refused"
    );
}

#[tokio::test]
async fn anonymize_refuses_a_request_naming_no_one() {
    // A certificate must say who ran the redaction.
    let engine = engine();
    let policy = policy();
    for by in ["", "   "] {
        let pending =
            analyze_with(&engine, sample(), std::slice::from_ref(&policy), &request()).await;
        assert_err!(
            engine
                .anonymize(
                    sample(),
                    pending,
                    &AnonymizeRequest::new(std::slice::from_ref(&policy), by),
                )
                .await,
            ErrorKind::Configuration,
            "`by`",
            "a request with `by` = {by:?} must be refused"
        );
    }
}

/// The letterhead a host would add: its name, the certificate's id and where to
/// verify it, and the zone its users read times in. The logo is the default,
/// the elide mark.
fn letterhead() -> Letterhead {
    Letterhead::new("nvisy.com")
        .with_reference("CERT-01A23177")
        .with_verify_url("https://nvisy.com/verify/CERT-01A23177")
        .with_timezone(jiff::tz::TimeZone::get("Asia/Karachi").expect("a known zone"))
}

/// What the host saw of the document: an upload.
fn history() -> [HistoryEvent; 1] {
    [HistoryEvent::new(
        "2026-11-30T23:41:00Z".parse().expect("a timestamp"),
        "ada@example.com",
        "uploaded the file".to_owned(),
    )]
}

#[tokio::test]
async fn a_certificate_renders_as_an_archival_pdf() {
    let anonymized = anonymize(&policy()).await;
    let pdf = anonymized
        .certificate
        .to_pdf(&letterhead(), &history())
        .expect("the certificate renders");
    write_artefact("sample", "certificate.pdf", &pdf);

    assert!(pdf.starts_with(b"%PDF-"), "a PDF file");
    assert!(
        pdf.windows(11).any(|window| window == b"pdfaid:part"),
        "declares its PDF/A conformance",
    );
    assert_eq!(
        anonymized
            .certificate
            .to_pdf(&letterhead(), &history())
            .expect("renders"),
        pdf,
        "the same certificate renders the same bytes",
    );
}

#[tokio::test]
async fn a_logo_that_is_not_its_format_is_refused() {
    let anonymized = anonymize(&policy()).await;
    let err = expect_err!(
        anonymized.certificate.to_pdf(
            &Letterhead::new("nvisy.com").with_logo(Logo::Png(Bytes::from_static(b"not a png"))),
            &history(),
        ),
        "a broken logo must not render"
    );
    assert_eq!(err.kind(), ErrorKind::Processing, "{err}");
}

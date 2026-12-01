//! The certificate anonymize issues: it names the file it read and
//! the one it wrote, the policies it ran under, and the applied
//! report it was read from, and anonymize refuses a file other
//! than the one analyzed.

mod fixtures;

use bytes::Bytes;
use elide::ErrorKind;
use elide::entity::LabelRef;
use elide_certificate::{HistoryEvent, Letterhead, Logo, PolicyRecord};
use elide_pipeline::file::{Document, Sha256};
use elide_pipeline::provider::{Deployment, Provider, RequestContext};
use elide_pipeline::{AnonymizeRequest, Anonymized, Certificate, Engine};
use elide_schema::policy::{LabelScope, Policy};
use elide_schema::redaction::{ModalityRedactions, TextRedaction};

use self::fixtures::write_artefact;

/// Who runs every redaction here, as its certificate names them.
const REDACTOR: &str = "redactor@example.com";

const SAMPLE_TXT: &[u8] = include_bytes!("testdata/sample.txt");
const NAME: &str = "sample.txt";

fn engine() -> Engine {
    Engine::new(Provider::new(Deployment::default()))
}

fn sample() -> Document {
    Document::new(NAME, Bytes::from_static(SAMPLE_TXT))
}

/// Remove every email address and phone number.
fn policy() -> Policy {
    Policy {
        id: uuid::Uuid::now_v7(),
        name: "remove-contacts".into(),
        scopes: vec![LabelScope::new(
            "contact",
            vec![
                LabelRef::new("email_address"),
                LabelRef::new("phone_number"),
            ],
        )],
        fallback: Some(ModalityRedactions {
            text: Some(TextRedaction::Remove),
            ..Default::default()
        }),
        ..Policy::default()
    }
}

/// A request asserting a purpose, so the certificate has something
/// of the caller's to carry.
fn request() -> RequestContext {
    let mut request = RequestContext::new();
    request.context.metadata.purpose = Some("records-request".into());
    request
}

async fn anonymize(policy: &Policy) -> Anonymized {
    let engine = engine();
    let audit = engine
        .analyze(sample(), std::slice::from_ref(policy), &request())
        .await
        .expect("analyze succeeds")
        .audit;
    engine
        .anonymize(
            sample(),
            audit,
            &AnonymizeRequest::new(std::slice::from_ref(policy), REDACTOR),
        )
        .await
        .expect("anonymize succeeds")
}

#[tokio::test]
async fn a_certificate_names_the_files_the_policies_and_the_report() {
    let policy = policy();
    let anonymized = anonymize(&policy).await;
    let certificate = &anonymized.certificate;

    // The files, by digests anyone can recompute with `sha256sum`.
    let document = &certificate.document;
    assert_eq!(document.name, NAME);
    assert_eq!(document.source, Sha256::of(SAMPLE_TXT));
    assert_eq!(document.output, Sha256::of(&anonymized.document.bytes));
    assert_ne!(
        document.source, document.output,
        "the policy removes contacts, so the output differs from the source",
    );

    // The policy, by a digest of what ran rather than its id alone.
    let [record] = certificate.policies.as_slice() else {
        panic!("one policy ran: {:?}", certificate.policies);
    };
    assert_eq!(record.id, policy.id);
    assert_eq!(record.name, policy.name);
    assert_eq!(
        record.digest,
        PolicyRecord::of(&policy)
            .expect("the policy serializes")
            .digest,
    );

    // Who ran it, and when it was issued: after the redaction it
    // certifies.
    assert_eq!(certificate.redacted_by, REDACTOR);
    let redacted_at = certificate.redaction.documents[0]
        .redacted_at
        .expect("the sample had findings to redact");
    assert!(certificate.issued_at >= redacted_at);

    // What the caller asserted, carried from analyze.
    assert_eq!(
        certificate.context.metadata.purpose.as_deref(),
        Some("records-request"),
    );

    // elide's certificate, tied to the applied report it was read
    // from.
    assert_eq!(certificate.redaction.digest, anonymized.report.digest());
    let [redacted] = certificate.redaction.documents.as_slice() else {
        panic!("one document was anonymized");
    };
    assert_eq!(redacted.name, NAME);
    assert!(
        !redacted.withheld.is_empty(),
        "the sample's contacts are withheld",
    );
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

#[test]
fn a_policy_digest_follows_its_content_not_its_id() {
    let policy = policy();
    let digest = |policy: &Policy| PolicyRecord::of(policy).expect("serializes").digest;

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
    let audit = engine
        .analyze(sample(), std::slice::from_ref(&policy), &request())
        .await
        .expect("analyze succeeds")
        .audit;
    let edited = Document::new(
        NAME,
        Bytes::from_static(b"Email someone@example.org instead."),
    );

    let Err(err) = engine
        .anonymize(
            edited,
            audit,
            &AnonymizeRequest::new(std::slice::from_ref(&policy), REDACTOR),
        )
        .await
    else {
        panic!("a file other than the one analyzed must be refused");
    };
    assert_eq!(err.kind(), ErrorKind::Configuration, "{err}");
    assert!(
        err.to_string()
            .contains("not the file this audit was analyzed from"),
        "the error says why; got: {err}",
    );
}

#[tokio::test]
async fn anonymize_refuses_a_request_naming_no_one() {
    // A certificate must say who ran the redaction.
    let engine = engine();
    let policy = policy();
    for by in ["", "   "] {
        let audit = engine
            .analyze(sample(), std::slice::from_ref(&policy), &request())
            .await
            .expect("analyze succeeds")
            .audit;
        let Err(err) = engine
            .anonymize(
                sample(),
                audit,
                &AnonymizeRequest::new(std::slice::from_ref(&policy), by),
            )
            .await
        else {
            panic!("a request with `by` = {by:?} must be refused");
        };
        assert_eq!(err.kind(), ErrorKind::Configuration, "{err}");
        assert!(
            err.to_string().contains("`by`"),
            "names the field; got: {err}"
        );
    }
}

/// The letterhead a host would add: its name, the certificate's id
/// and where to verify it, an upload it saw, and the zone its users
/// read times in. The logo is the default, the elide mark.
fn letterhead() -> Letterhead {
    Letterhead::new("nvisy.com")
        .with_reference("CERT-01A23177")
        .with_verify_url("https://nvisy.com/verify/CERT-01A23177")
        .with_timezone(jiff::tz::TimeZone::get("Asia/Karachi").expect("a known zone"))
        .with_event(HistoryEvent::new(
            "2026-11-30T23:41:00Z".parse().expect("a timestamp"),
            "ada@example.com",
            "uploaded the file",
        ))
}

#[tokio::test]
async fn a_certificate_renders_as_an_archival_pdf() {
    let anonymized = anonymize(&policy()).await;
    let pdf = anonymized
        .certificate
        .to_pdf(&letterhead())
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
            .to_pdf(&letterhead())
            .expect("renders"),
        pdf,
        "the same certificate renders the same bytes",
    );
}

#[tokio::test]
async fn a_logo_that_is_not_its_format_is_refused() {
    let anonymized = anonymize(&policy()).await;
    let Err(err) = anonymized.certificate.to_pdf(
        &Letterhead::new("nvisy.com").with_logo(Logo::Png(Bytes::from_static(b"not a png"))),
    ) else {
        panic!("a broken logo must not render");
    };
    assert_eq!(err.kind(), ErrorKind::Processing, "{err}");
}

//! End-to-end tests for the templates shipped in [`elide_runtime_template`].
//!
//! Each test submits a template through the full analyze →
//! anonymize pipeline against the plaintext sample and asserts
//! on the redacted output bytes. That's the strongest form of
//! coverage: proves the template's rule dispatch, the group
//! synthesis, and the operator wiring all agree end-to-end,
//! rather than any one layer in isolation.

mod support;

use elide_runtime::provider::KeyConfig;
use elide_runtime::{AnonymizeRequest, Engine};
use elide_runtime_template::{
    GdprArticle9Treatment, GdprSensitiveScope, HipaaAccountNumbers, HipaaDeidMethod, PciDssPart,
    PciPanRender, PolicyTemplate, Template,
};
use zeroize::Zeroizing;

use self::support::{REDACTOR, analyze, body, engine, expect_err, sample};

/// The sample's email address.
const EMAIL: &str = "jane.doe@example.com";

/// The sample's phone number.
const PHONE: &str = "415-555-0142";

/// The sample's SSN.
const SSN: &str = "123-45-6789";

/// The key a keyed-operator template redacts with. Supplied per
/// request, so the engine itself carries none.
fn key() -> KeyConfig {
    KeyConfig::Static {
        key: Zeroizing::new(b"elide-runtime-template-test-key-32bytes!".to_vec()),
    }
}

/// Run `template` through analyze + anonymize against the sample
/// and return the redacted body as a UTF-8 string.
async fn apply(engine: &Engine, template: Template, key: Option<&KeyConfig>) -> String {
    let policies = std::slice::from_ref(&template.policy);
    let analyzed = analyze(engine, sample(), policies).await;
    let redacted = engine
        .anonymize(
            sample(),
            analyzed,
            &AnonymizeRequest {
                key,
                ..AnonymizeRequest::new(policies, REDACTOR)
            },
        )
        .await
        .expect("anonymize succeeds");
    body(&redacted)
}

/// Assert none of `gone` (each a `(value, why)` pair) survives in
/// `body`.
#[track_caller]
fn assert_gone(body: &str, gone: &[(&str, &str)]) {
    for (value, why) in gone {
        assert!(!body.contains(value), "{why}; body was:\n{body}");
    }
}

/// Assert every one of `kept` (each a `(value, why)` pair) survives
/// in `body`.
#[track_caller]
fn assert_kept(body: &str, kept: &[(&str, &str)]) {
    for (value, why) in kept {
        assert!(body.contains(value), "{why}. Body:\n{body}");
    }
}

#[tokio::test]
async fn hipaa_safe_harbor_erases_contact_info_from_sample() {
    let template = PolicyTemplate::HipaaDeidentification {
        method: HipaaDeidMethod::SafeHarbor,
        accounts: HipaaAccountNumbers::Standard,
    }
    .build();
    let body = apply(&engine(), template, None).await;
    // The sample carries an email, a phone, and an SSN: every
    // one falls in a HIPAA identifier category and should be
    // gone from the output. (Address is present too but the
    // spec runs NER off, so it isn't detected here.)
    assert_gone(
        &body,
        &[
            (EMAIL, "email must be erased under HIPAA Safe Harbor"),
            (
                "office@example.com",
                "email must be erased under HIPAA Safe Harbor",
            ),
            (PHONE, "phone must be erased under HIPAA Safe Harbor"),
            (SSN, "SSN must be erased under HIPAA Safe Harbor"),
        ],
    );
}

#[tokio::test]
async fn hipaa_limited_data_set_erases_contact_info_from_sample() {
    // The sample carries only labels that erase under both Safe
    // Harbor and LDS (email, phone, SSN, address, name). The
    // distinguishing survivor set for LDS (dates, ages, ZIP)
    // isn't in this sample: that split is proved by
    // `elide-runtime-template`'s unit tests. This test's job is to
    // confirm the LDS template wires end-to-end through the
    // engine and erases what §164.514(e)(2) tells it to.
    let template = PolicyTemplate::HipaaDeidentification {
        method: HipaaDeidMethod::LimitedDataSet,
        accounts: HipaaAccountNumbers::Standard,
    }
    .build();
    let body = apply(&engine(), template, None).await;
    assert_gone(
        &body,
        &[
            (EMAIL, "email must be erased under HIPAA LDS"),
            (PHONE, "phone must be erased under HIPAA LDS"),
            (SSN, "SSN must be erased under HIPAA LDS"),
        ],
    );
}

#[tokio::test]
async fn hipaa_expert_determination_pseudonymizes_contact_info_from_sample() {
    // Expert Determination's bulk terminal is Pseudonymize, so
    // the raw identifiers must be gone even though the surrogate
    // value is random. The unit tests prove the operator wiring;
    // this test confirms end-to-end that the scaffold analyzes
    // and anonymizes the sample.
    let template = PolicyTemplate::HipaaDeidentification {
        method: HipaaDeidMethod::ExpertDetermination,
        accounts: HipaaAccountNumbers::Standard,
    }
    .build();
    let body = apply(&engine(), template, None).await;
    assert_gone(
        &body,
        &[
            (EMAIL, "email must not survive verbatim under HIPAA ED"),
            (PHONE, "phone must not survive verbatim under HIPAA ED"),
            (SSN, "SSN must not survive verbatim under HIPAA ED"),
        ],
    );
}

#[tokio::test]
async fn gdpr_article_9_leaves_non_special_categories_alone() {
    // The sample contains contact info + an SSN but nothing from
    // the Article 9 special categories (no religion, ethnicity,
    // health data, biometric, sexual orientation, etc.). So the
    // GDPR template should redact nothing: the output equals
    // the input.
    let body = apply(
        &engine(),
        PolicyTemplate::GdprArticle9 {
            treatment: GdprArticle9Treatment::Erase,
            scope: GdprSensitiveScope::Article9,
        }
        .build(),
        None,
    )
    .await;
    assert_kept(
        &body,
        &[
            (EMAIL, "GDPR Article 9 doesn't cover email; must survive"),
            (SSN, "GDPR Article 9 doesn't cover SSN; must survive"),
        ],
    );
}

#[tokio::test]
async fn pci_dss_pan_truncate_leaves_non_pan_labels_alone() {
    // The sample has no `payment_card` entity: the PCI truncate
    // template targets exactly one label, so the sample should
    // round-trip unchanged.
    let body = apply(
        &engine(),
        PolicyTemplate::PciDss {
            part: PciDssPart::PanRender {
                render: PciPanRender::Truncate,
            },
        }
        .build(),
        None,
    )
    .await;
    assert_kept(
        &body,
        &[
            (EMAIL, "PCI PAN template doesn't cover email; must survive"),
            (SSN, "PCI PAN template doesn't cover SSN; must survive"),
        ],
    );
}

#[tokio::test]
async fn pci_dss_sav_erase_leaves_non_sav_labels_alone() {
    // The sample has no `card_security_code` entity: the PCI SAV
    // template targets exactly one label, so the sample should
    // round-trip unchanged. (The distinguishing behavior: erasing
    // a real CVV: needs the richer sample fixture tracked in
    // #366.)
    let body = apply(
        &engine(),
        PolicyTemplate::PciDss {
            part: PciDssPart::SavErase,
        }
        .build(),
        None,
    )
    .await;
    assert_kept(
        &body,
        &[
            (EMAIL, "PCI SAV template doesn't cover email; must survive"),
            (SSN, "PCI SAV template doesn't cover SSN; must survive"),
        ],
    );
}

#[tokio::test]
async fn pci_dss_pan_hmac_requires_a_key() {
    // Without a key on the anonymize request, compiling the HMAC
    // template's HmacHash operator fails at anonymize-time with
    // a Configuration error. Proves the template wires the right
    // capability requirement into place.
    let template = PolicyTemplate::PciDss {
        part: PciDssPart::PanRender {
            render: PciPanRender::HmacSha256,
        },
    }
    .build();
    let engine = engine();
    let analyzed = analyze(&engine, sample(), std::slice::from_ref(&template.policy)).await;
    let err = expect_err!(
        engine
            .anonymize(
                sample(),
                analyzed,
                &AnonymizeRequest::new(std::slice::from_ref(&template.policy), REDACTOR),
            )
            .await,
        "anonymize must fail when the request supplies no key"
    );
    assert!(
        err.to_string().contains("KeyProvider"),
        "expected error naming the missing KeyProvider; got: {err}",
    );
}

#[tokio::test]
async fn pci_dss_pan_hmac_runs_with_a_key() {
    // Sample has no PAN, so the redacted body still matches the
    // input verbatim: the test is that anonymize succeeds when
    // the request carries a key, which is the only PCI-template-
    // specific setup the operator needs.
    let body = apply(
        &engine(),
        PolicyTemplate::PciDss {
            part: PciDssPart::PanRender {
                render: PciPanRender::HmacSha256,
            },
        }
        .build(),
        Some(&key()),
    )
    .await;
    assert!(
        body.contains(EMAIL),
        "sample carries no PAN; contact info must survive verbatim. Body:\n{body}",
    );
}

#[tokio::test]
async fn ccpa_erases_contact_info_and_identifiers_from_sample() {
    // CCPA §(A) identifiers include email, phone, and SSN -
    // every one shows up in the sample and should be redacted
    // under the shipped template. (Address is present too but
    // the spec runs NER off, so it isn't detected here.)
    let body = apply(&engine(), PolicyTemplate::Ccpa.build(), None).await;
    assert_gone(
        &body,
        &[
            (EMAIL, "email is a CCPA §(A) identifier; must be erased"),
            (PHONE, "phone is a CCPA §(A) identifier; must be erased"),
            (SSN, "SSN is a CCPA §(A) identifier; must be erased"),
        ],
    );
}

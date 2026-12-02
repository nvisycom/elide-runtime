//! Redaction: [`Engine::anonymize`], the second half of the pass,
//! and the [`AnonymizeRequest`] it runs under.
//!
//! Where analyze reports, this applies. Most of what the function
//! does before it reaches the orchestrator is refusal: each check is
//! a way an audit can fail to describe the document in hand, and
//! each would otherwise return the wrong bytes with a clean `Ok`.

use elide::{Error, ErrorKind, Result};
use elide_runtime_certificate::{Certificate, DocumentRecord, PolicyRecord};
use elide_runtime_governance::policy::Policy;
use elide_runtime_provider::{KeyConfig, Pass};
use jiff::Timestamp;

use super::Engine;
use super::hidden::removals;
use super::report::{document_names, encode_redacted, has_documents, names_a_document};
use crate::audit::{Anonymized, Audit};
use crate::file::{Document, Sha256};

/// What a caller asks of one [`Engine::anonymize`]: the policies to
/// apply, the key for keyed operators, and who is asking.
///
/// The redaction counterpart to the [`RequestContext`] analyze
/// takes. Each field is the caller's per call, not the audit's:
/// policies stay live between the two passes, a key is never
/// recorded, and the actor is whoever runs this pass.
///
/// [`RequestContext`]: elide_runtime_provider::RequestContext
#[derive(Debug, Clone, Copy)]
pub struct AnonymizeRequest<'a> {
    /// The policies to apply, in precedence order.
    ///
    /// The label catalog is re-derived from them on every call, so
    /// a policy edited since analyze takes effect here. Pass the
    /// set analyze ran under unless the change is intended.
    pub policies: &'a [Policy],
    /// The key [`HmacHash`] and [`Encrypt`] resolve against.
    ///
    /// It belongs to the caller asking for redaction rather than
    /// the process serving them, so it arrives per call and is
    /// never recorded. `None` is right when no policy names a keyed
    /// operator; a policy that names one without a key fails the
    /// call.
    ///
    /// [`Encrypt`]: elide_runtime_governance::redaction::TextRedaction::Encrypt
    /// [`HmacHash`]: elide_runtime_governance::redaction::TextRedaction::HmacHash
    pub key: Option<&'a KeyConfig>,
    /// Who runs this redaction, as the certificate names them: an
    /// account, an email, a service.
    ///
    /// Recorded as the certificate's
    /// [`redacted_by`](Certificate::redacted_by), the way a
    /// reviewer is recorded on each decision they make. It must not
    /// be blank: a certificate that names no one cannot say who
    /// answers for the redaction. A service running unattended
    /// names itself.
    pub by: &'a str,
}

impl<'a> AnonymizeRequest<'a> {
    /// A request to apply `policies`, run by `by`, with no key.
    #[must_use]
    pub const fn new(policies: &'a [Policy], by: &'a str) -> Self {
        Self {
            policies,
            key: None,
            by,
        }
    }

    /// The request with `key` for keyed operators.
    #[must_use]
    pub const fn with_key(mut self, key: &'a KeyConfig) -> Self {
        self.key = Some(key);
        self
    }
}

impl Engine {
    /// Apply the request's policies and the audit's reviewer
    /// decisions to `document`, returning it redacted with the record
    /// of what was redacted and the certificate to hand over with it.
    ///
    /// `audit` is consumed: applying it is final, and what comes
    /// back is elide's read-only [`AppliedReport`], each entity's
    /// trail ending in the redaction that ran on it. To anonymize
    /// again, restore the stored audit.
    ///
    /// `document` must be the file analyzed, byte for byte: the
    /// report's entities sit at offsets into it, so it is checked
    /// against the audit's [`source`](Audit::source) digest. The
    /// [`Certificate`] then names that file, the one written, every
    /// policy applied by digest, and who ran it.
    ///
    /// The label catalog is re-derived on every call, from two
    /// sources. The request's policies bring the scopes and the
    /// rules, so governance stays live between the two passes. The
    /// audit brings the labels the analyze *request* introduced,
    /// because a caller re-supplies policies but not the
    /// [`RequestContext`] — and a custom label missing from the
    /// catalog is a label a policy scope cannot resolve, which fails
    /// the call rather than redacting nothing.
    ///
    /// What must *not* drift travels on the audit for the same
    /// reason: the recognition context, the codec params, and that
    /// vocabulary, all as [`analyze`](Self::analyze) saw them.
    ///
    /// # Composition
    ///
    /// Rules attach in submission order, first match wins across
    /// the whole set. Every predicate filters by its own policy's
    /// declared labels, so a rule in policy A cannot fire on labels
    /// only B declared. Policy fallbacks attach after every
    /// policy's rules, so a coarse baseline does not shadow a
    /// later, more specific one.
    ///
    /// [`Pseudonymize`] draws from a per-policy vault: one policy
    /// pseudonymising an entity twice gets one surrogate, two
    /// policies get independent ones.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`](ErrorKind::Configuration) for a
    /// request naming no one in [`by`](AnonymizeRequest::by), a
    /// policy that cannot compile, an audit that was never
    /// analyzed, or a document that is not the one analyzed, and
    /// [`MalformedInput`](ErrorKind::MalformedInput) for a document
    /// the codec cannot decode.
    ///
    /// [`AppliedReport`]: elide::report::AppliedReport
    /// [`Pseudonymize`]: elide_runtime_governance::redaction::TextRedaction::Pseudonymize
    /// [`RequestContext`]: elide_runtime_provider::RequestContext
    pub async fn anonymize(
        &self,
        document: Document,
        audit: Audit,
        request: &AnonymizeRequest<'_>,
    ) -> Result<Anonymized> {
        // The certificate names whoever ran this; a blank name
        // would issue one that answers to no one.
        if request.by.trim().is_empty() {
            return Err(Error::new(
                ErrorKind::Configuration,
                "anonymize: the request names no one in `by`; the certificate must say \
                 who ran the redaction",
            ));
        }

        let name = document.name.clone();

        // An audit describing no document was never analyzed.
        // Applying it would return the document unredacted and
        // report success, which reads exactly like "nothing to
        // redact" — so refuse instead of handing back bytes a
        // caller may believe are clean.
        if !has_documents(&audit.report) {
            return Err(Error::new(
                ErrorKind::Configuration,
                "anonymize: the audit describes no document; analyze must run first",
            ));
        }

        // The name is the join key between the two passes: it roots
        // every part path in the report, and elide matches a
        // document to its entities by it. A name the report does
        // not carry matches nothing, and elide skips that document
        // rather than failing — so without this the call returns
        // the original bytes, unredacted, with a clean `Ok`. That is
        // the same fault the check above refuses, reached by a
        // different route: an audit rebuilt against a re-derived or
        // normalised filename.
        if !names_a_document(&audit.report, name.as_str()) {
            let known: Vec<&str> = document_names(&audit.report).collect();
            return Err(Error::new(
                ErrorKind::Configuration,
                format!(
                    "anonymize: this audit describes {known:?}, not `{name}`. The \
                     document must carry the name it was analyzed under, since the \
                     report keys its entities by it.",
                ),
            ));
        }

        // The name matching is not enough: the report's entities sit
        // at offsets into the bytes analyzed, and in any others they
        // land on different content, redacting the wrong spans and
        // leaving the right ones. Hashed only now, past the checks
        // that cost nothing.
        let source = Sha256::of(&document.bytes);
        if source != audit.source {
            return Err(Error::new(
                ErrorKind::Configuration,
                format!(
                    "anonymize: `{name}` is not the file this audit was analyzed from: \
                     its SHA-256 is {source}, the audit's is {}",
                    audit.source,
                ),
            ));
        }

        let correlation_id = document.correlation_id;
        let extension = document.extension.clone();
        let content_type = document.content_type.clone();
        let mut decoded = self.decode(document, audit.codec).await?;

        // From the audit, not a fresh request: anonymize compiles
        // the vocabulary analyze detected with.
        let pass = Pass {
            policies: request.policies,
            context: &audit.context,
            recognition: &audit.recognition,
            correlation_id,
        };
        // The review decides which flagged hidden content goes; the
        // provider redacts by that decision.
        let catalog = elide_runtime_provider::catalog(pass.policies, pass.recognition)?;
        let removed = removals(&audit.report, &catalog);
        let orchestrator = self
            .provider()
            .anonymize_orchestrator(&pass, &removed, request.key)?;

        let report = orchestrator
            .anonymize_with(&mut decoded, audit.report)
            .await?;
        let bytes = encode_redacted(&decoded.document)?;

        let certificate = Certificate {
            document: DocumentRecord {
                name: name.clone(),
                content_type: content_type.clone(),
                source,
                output: Sha256::of(&bytes),
            },
            policies: request
                .policies
                .iter()
                .map(PolicyRecord::of)
                .collect::<Result<_>>()?,
            context: audit.context,
            redacted_by: request.by.to_owned(),
            issued_at: Timestamp::now(),
            redaction: report.certificate(),
        };

        Ok(Anonymized {
            document: Document {
                name,
                bytes,
                extension,
                content_type,
                correlation_id,
            },
            report,
            certificate,
        })
    }
}

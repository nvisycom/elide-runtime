//! Redaction: [`Engine::anonymize`], the second half of the pass, and the
//! [`AnonymizeRequest`] it runs under.
//!
//! Where analyze reports, this applies. Most of what the function does before
//! it reaches the orchestrator is refusal: each check is a way a pending report
//! can fail to describe the document in hand, and each would otherwise return
//! the wrong bytes with a clean `Ok`.

use std::collections::HashSet;

use bytes::Bytes;
use elide::audit::AuditKindTag;
use elide::audit::review::ManualIntent;
use elide::codec::Document as CodecDocument;
use elide::report::{AppliedReport, Report};
use elide::{Error, ErrorKind, Result};
use elide_runtime_certificate::{Certificate, DocumentRecord, PolicyRecord};
use elide_runtime_governance::policy::Policy;
use elide_runtime_provider::{KeyConfig, Pass};

use super::Engine;
use super::hidden::removals;
use crate::file::{Document, Sha256};
use crate::pending::{PendingReport, Source};

/// What [`Engine::anonymize`] produced: the redacted document and its record.
///
/// The record is what was redacted, with the certificate to hand over beside
/// the document.
pub struct AnonymizedDocument {
    /// The document, redacted and re-encoded in its own format.
    pub document: Document,
    /// What was redacted, by which operator under which rule.
    ///
    /// This is elide's applied report, each entity's trail ending in its
    /// redaction. It is read-only, so it is never reviewed or applied again;
    /// keep its [digest], and read a stored one back with [`Schema::read`].
    ///
    /// [digest]: AppliedReport::digest
    /// [`Schema::read`]: elide::schema::Schema::read
    pub report: AppliedReport,
    /// The certificate to hand over with it: what was withheld, and why.
    ///
    /// It also names the files read and written and the policies it ran under.
    /// It holds none of what it withheld but what a reviewer's reason quotes.
    pub certificate: Certificate,
}

/// What a caller asks of one [`Engine::anonymize`]: policies, a key, an actor.
///
/// The policies are the ones to apply, the key serves the keyed operators, and
/// the actor is who is asking.
///
/// The redaction counterpart to the [`RequestContext`] analyze takes. Each
/// field is the caller's per call, not the pending report's: policies stay live
/// between the two passes, a key is never recorded, and the actor is whoever
/// runs this pass.
///
/// [`RequestContext`]: elide_runtime_provider::RequestContext
#[derive(Debug, Clone, Copy)]
pub struct AnonymizeRequest<'a> {
    /// The policies to apply, in precedence order.
    ///
    /// The label catalog is re-derived from them on every call, so a policy
    /// edited since analyze takes effect here. Pass the set analyze ran under
    /// unless the change is intended.
    pub policies: &'a [Policy],
    /// The key [`HmacHash`] and [`Encrypt`] resolve against.
    ///
    /// It belongs to the caller asking for redaction rather than the process
    /// serving them, so it arrives per call and is never recorded. `None` is
    /// right when no policy names a keyed operator; a policy that names one
    /// without a key fails the call.
    ///
    /// [`Encrypt`]: elide_runtime_governance::redaction::TextRedaction::Encrypt
    /// [`HmacHash`]: elide_runtime_governance::redaction::TextRedaction::HmacHash
    pub key: Option<&'a KeyConfig>,
    /// Who runs this redaction, as the certificate names them: an account, an
    /// email, a service.
    ///
    /// Recorded as the certificate's [`redacted_by`], the way a reviewer is
    /// recorded on each decision they make. It must not be blank: a certificate
    /// that names no one cannot say who answers for the redaction. A service
    /// running unattended names itself.
    ///
    /// [`redacted_by`]: Certificate::redacted_by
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
    /// Redact `document` under the request's policies and the pending report's
    /// review.
    ///
    /// It applies the request's policies and the pending report's reviewer
    /// decisions, and returns the document redacted with the record of what was
    /// redacted and the certificate to hand over with it.
    ///
    /// `pending` is consumed: applying it is final, and what comes back is
    /// elide's read-only [`AppliedReport`], each entity's trail ending in the
    /// redaction that ran on it. To anonymize again, read the stored pending
    /// report back.
    ///
    /// `document` must be the file analyzed, byte for byte and read as the same
    /// format: the report's entities sit at offsets into it, so it is checked
    /// against the pending report's [`source`] and the format its report was
    /// walked as. The [`Certificate`] then names that file, sealed, the
    /// one written, every policy applied by digest, and who ran it.
    ///
    /// The request's policies are compiled afresh, so governance stays live
    /// between the two passes; what must not drift (the context, the
    /// vocabularies, the decode) is the pending report's [`Replay`], as
    /// [`analyze`] ran under it.
    ///
    /// # Composition
    ///
    /// Rules attach in submission order, first match wins across the whole set.
    /// Every predicate filters by its own policy's declared labels, so a rule
    /// in policy A cannot fire on labels only B declared. Policy fallbacks
    /// attach after every policy's rules, so a coarse baseline does not shadow
    /// a later, more specific one.
    ///
    /// [`Pseudonymize`] draws from a per-policy vault: one policy
    /// pseudonymising an entity twice gets one surrogate, two policies get
    /// independent ones.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] for a request naming no one in [`by`], a
    /// policy that cannot compile or names a keyed operator with no [`key`], a
    /// pending report that was never analyzed, an entity a reviewer added or
    /// relabelled under a label no policy scopes, or a document that is not
    /// the one analyzed (other bytes, or the same read as another format);
    /// [`MalformedInput`] for a document the codec cannot decode; and
    /// [`Redaction`] when the redacted document cannot be encoded.
    ///
    /// [`Pseudonymize`]: elide_runtime_governance::redaction::TextRedaction::Pseudonymize
    /// [`source`]: PendingReport::source
    /// [`Replay`]: crate::Replay
    /// [`analyze`]: Self::analyze
    /// [`Configuration`]: ErrorKind::Configuration
    /// [`by`]: AnonymizeRequest::by
    /// [`key`]: AnonymizeRequest::key
    /// [`MalformedInput`]: ErrorKind::MalformedInput
    /// [`Redaction`]: ErrorKind::Redaction
    pub async fn anonymize(
        &self,
        document: Document,
        pending: PendingReport,
        request: &AnonymizeRequest<'_>,
    ) -> Result<AnonymizedDocument> {
        // The certificate names whoever ran this; a blank name
        // would issue one that answers to no one.
        if request.by.trim().is_empty() {
            return Err(Error::new(
                ErrorKind::Configuration,
                "anonymize: the request names no one in `by`; the certificate must say \
                 who ran the redaction",
            ));
        }

        // A pending report describing nothing was never analyzed: applying
        // it would hand back the document unredacted with a clean
        // `Ok`, which reads exactly like "nothing to redact".
        if pending.report.parts().ids().next().is_none() {
            return Err(Error::new(
                ErrorKind::Configuration,
                "anonymize: the pending report describes no document; analyze must run first",
            ));
        }
        refuse_another_file(&document, &pending.source)?;
        // Under the hidden-content policy elide recorded on the report, so
        // the second decode yields the content analyze addressed.
        let policy = pending.report.policy().clone();
        let mut decoded = self
            .decode(&document, pending.replay.codec, &policy)
            .await?;
        refuse_another_format(&document, &decoded, &pending.report)?;

        // From the pending report, not a fresh request: anonymize compiles
        // the vocabulary analyze detected with.
        let pass = Pass::new(
            request.policies,
            &pending.replay.context,
            &pending.replay.recognition,
            document.correlation_id,
        )?;
        refuse_unscoped_reviewer_labels(&pending.report, request.policies)?;
        // The review decides which flagged hidden content goes; the
        // provider redacts by that decision.
        let removed = removals(&pending.report, pass.catalog());
        let orchestrator = self
            .provider()
            .anonymize_orchestrator(&pass, &removed, request.key)?;

        let report = orchestrator
            .anonymize_with(&mut decoded, pending.report)
            .await?;
        let bytes = encode_redacted(&decoded)?;

        let certificate = Certificate::issue(
            &report,
            pass.catalog(),
            DocumentRecord {
                name: document.name.clone(),
                content_type: document.content_type.clone(),
                sealed: pending.source.salt.seal(&document.bytes),
                output: Sha256::of(&bytes),
            },
            request.policies.iter().map(PolicyRecord::of).collect(),
            pending.replay.context.clone(),
            request.by.to_owned(),
        );

        Ok(AnonymizedDocument {
            document: Document { bytes, ..document },
            report,
            certificate,
        })
    }
}

/// Refuse an entity in `report` a reviewer added or relabelled under a label
/// none of `policies` scopes.
///
/// A policy acts only on the labels it scopes, so such an entity would reach no
/// rule or fallback and ship unredacted: an addition a reviewer marked to go,
/// or a detection a relabel would quietly un-redact. Keeping an entity is what
/// a suppression says, so one the reviewer suppressed is left alone. A
/// detection under a label the request introduced but no policy scopes is not
/// a reviewer's choice; [`PendingReport::unhandled`] lists it.
///
/// [`PendingReport::unhandled`]: crate::PendingReport::unhandled
fn refuse_unscoped_reviewer_labels(report: &Report, policies: &[Policy]) -> Result<()> {
    let scoped: HashSet<_> = policies.iter().flat_map(Policy::label_scope).collect();
    let unscoped = report
        .parts()
        .entities()
        .map(|found| found.entity())
        .find(|entity| {
            !entity.is_suppressed()
                && !scoped.contains(entity.label())
                && entity.line().any(|event| {
                    event.tag() == AuditKindTag::Included
                        || matches!(event.intent(), Some(ManualIntent::Relabel { .. }))
                })
        });
    let Some(entity) = unscoped else {
        return Ok(());
    };
    Err(Error::new(
        ErrorKind::Configuration,
        format!(
            "anonymize: a reviewer labelled entity `{}` as `{}`, a label no policy scopes, \
             so nothing can redact it: scope the label in a policy, relabel it, or \
             suppress it to keep it",
            entity.id(),
            entity.label(),
        ),
    ))
}

/// Refuse a `document` other than the one `source` names.
///
/// The report's entities sit at offsets into the bytes analyzed, and in any
/// others land on different content. elide refuses a report on another document
/// too, but only once decoded; this costs a hash, and names the file and both
/// digests.
fn refuse_another_file(document: &Document, source: &Source) -> Result<()> {
    let sha256 = Sha256::of(&document.bytes);
    if sha256 == source.sha256 {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Configuration,
        format!(
            "anonymize: `{}` is not the file this pending report was analyzed from: \
             its SHA-256 is {sha256}, the pending report's is {}",
            document.name, source.sha256,
        ),
    ))
}

/// Refuse a `document` decoded as another format than `report` was walked as.
///
/// The same bytes read as another format (a `.csv` renamed `.txt`, another
/// extension override) decode to other content, and neither the bytes' digest
/// nor elide's can tell.
fn refuse_another_format(
    document: &Document,
    decoded: &CodecDocument,
    report: &Report,
) -> Result<()> {
    let format = decoded.format_id();
    if format.as_str() == report.format() {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Configuration,
        format!(
            "anonymize: `{}` reads as `{format}`, but the pending report was analyzed as `{}`; \
             give it the name or extension it had at analyze",
            document.name,
            report.format(),
        ),
    ))
}

/// Re-encode the redacted document into its own format.
///
/// The codec's error is mapped to a redaction-stage one, so a failure here is
/// not mistaken for malformed input.
fn encode_redacted(document: &CodecDocument) -> Result<Bytes> {
    let content = document.encode().map_err(|err| {
        Error::new(
            ErrorKind::Redaction,
            format!("post-apply encode failed: {err}"),
        )
    })?;
    Ok(content.into_bytes())
}

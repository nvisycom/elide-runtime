//! Detection: [`Engine::analyze`], its re-run counterpart
//! [`Engine::re_analyze`], and the driver both share.
//!
//! The two entry points differ only in what they seed enrichment with — nothing
//! on a first pass, a previous pass's artifacts on a re-run — so they share one
//! driver rather than two that can drift.

use elide::report::Artifacts;
use elide::{Error, ErrorKind, Result};
use elide_runtime_governance::policy::Policy;
use elide_runtime_provider::{Pass, RequestContext};

use super::Engine;
use super::hidden::removals;
use crate::file::Document;
use crate::pending::{PendingReport, Replay, Source};

/// What [`Engine::analyze`] produced: the [`PendingReport`], and beside it the
/// enrichment the pass extracted.
///
/// Apart because they are governed apart. A pending report is references and
/// decisions, and the issuer's to keep (see [`PendingReport`]). The
/// [`Artifacts`] are content: an OCR layout or a transcript *is* the source
/// text. Keeping them off the pending report means serializing one never writes
/// out the document; a caller that wants them persists them deliberately, to
/// [re-analyze] without paying for OCR or speech-to-text twice.
///
/// [re-analyze]: Engine::re_analyze
pub struct AnalyzedDocument {
    /// What detection found, and what the policies would do about it: the
    /// reviewable half.
    pub pending: PendingReport,
    /// The enrichment the pass extracted, such as an OCR layout or transcript.
    ///
    /// Empty for a document that needs none (text, tabular). Govern it as the
    /// document itself.
    pub artifacts: Artifacts,
}

impl Engine {
    /// Analyze one document into a [`PendingReport`] and the enrichment beside
    /// it.
    ///
    /// Decodes `document`, drives [`Orchestrator::analyze`], and returns an
    /// [`AnalyzedDocument`]: the pending report over the report it produced —
    /// the document's own content *and* every part nested in it (DOCX embedded
    /// images, archive members, ...) — with the request settings anonymize
    /// replays, plus the [`Artifacts`] the pass extracted. The artifacts stay
    /// off the pending report because they carry document content; see
    /// [`AnalyzedDocument`].
    ///
    /// `policies` contributes the label catalog that drives recognizer
    /// dispatch. Each carries its own [`LabelScope`]s, and a [`LabelInScope`]
    /// predicate can only name a group its own policy declared — enforced at
    /// request compile.
    ///
    /// The catalog is not persisted: [`anonymize`] re-derives it from the
    /// policy set it is handed. Pass the same set there, so rule bodies match
    /// against a catalog they helped define. See that method for how rules
    /// compose.
    ///
    /// # Overlap clustering
    ///
    /// elide clusters overlapping detections and picks one winner per cluster,
    /// stamping its attribution on every member. Two policies whose entities
    /// overlap can therefore each see the other's attribution on shared
    /// members: elide does not segment clusters by policy.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] for a policy that cannot compile,
    /// [`MalformedInput`] for a document the codec cannot decode,
    /// [`CapabilityUnavailable`] for one no pipeline can read, and
    /// [`Processing`] when the operating system gives no randomness for its
    /// [`Source`]'s salt.
    ///
    /// [`LabelInScope`]: elide_runtime_governance::policy::Predicate::LabelInScope
    /// [`LabelScope`]: elide_runtime_governance::policy::LabelScope
    /// [`Orchestrator::analyze`]: elide::Orchestrator::analyze
    /// [`anonymize`]: Self::anonymize
    /// [`Configuration`]: ErrorKind::Configuration
    /// [`MalformedInput`]: ErrorKind::MalformedInput
    /// [`CapabilityUnavailable`]: ErrorKind::CapabilityUnavailable
    /// [`Processing`]: ErrorKind::Processing
    pub async fn analyze(
        &self,
        document: Document,
        policies: &[Policy],
        request: &RequestContext,
    ) -> Result<AnalyzedDocument> {
        // A first pass is a re-run seeded with nothing: every group
        // enriches from scratch. Sharing the driver keeps the two
        // entry points from drifting.
        self.drive(document, policies, request, None).await
    }

    /// Re-detect over `document`, reusing a previous pass's enrichment.
    ///
    /// Recognition is seeded with that enrichment, so the OCR/transcript is
    /// reused instead of recomputed.
    ///
    /// The re-run counterpart to [`analyze`], for detection separated in time
    /// from a first pass: after a review gap, re-run with an added recognizer
    /// or a narrowed policy set without paying for OCR/STT again — which also
    /// keeps entity offsets meaningful, since a second transcript need not
    /// agree with the first.
    ///
    /// `prior` must be the artifacts this same document produced: seeding one
    /// document's enrichment into another's analysis would yield entity offsets
    /// into content that is not there.
    ///
    /// # Errors
    ///
    /// As [`analyze`], and [`MalformedInput`] when `prior` was produced from
    /// another document.
    ///
    /// [`analyze`]: Self::analyze
    /// [`MalformedInput`]: ErrorKind::MalformedInput
    pub async fn re_analyze(
        &self,
        document: Document,
        policies: &[Policy],
        request: &RequestContext,
        prior: &Artifacts,
    ) -> Result<AnalyzedDocument> {
        self.drive(document, policies, request, Some(prior)).await
    }

    /// The shared driver behind [`analyze`] and [`re_analyze`]: decode, detect
    /// seeded with `prior` (none on a first pass), then record each entity's
    /// policy pick.
    ///
    /// [`analyze`]: Self::analyze
    /// [`re_analyze`]: Self::re_analyze
    async fn drive(
        &self,
        document: Document,
        policies: &[Policy],
        request: &RequestContext,
        prior: Option<&Artifacts>,
    ) -> Result<AnalyzedDocument> {
        let source = Source::of(&document.bytes)?;
        let pass = Pass::new(
            policies,
            &request.context,
            &request.recognition,
            document.correlation_id,
        )?;
        let mut handle = self
            .decode(&document, request.codec, &request.hidden_content_policy)
            .await?;
        let orchestrator = self
            .provider()
            .analyze_orchestrator(&pass, &request.selection)?;
        let elide::report::AnalyzedDocument {
            mut report,
            artifacts,
        } = match prior {
            None => orchestrator.analyze(&mut handle).await?,
            Some(prior) => orchestrator.re_analyze(&mut handle, prior).await?,
        };
        // A document whose codec resolved to a modality with no
        // registered pipeline produces no part at all, and nothing
        // downstream can act on it.
        if report.parts().ids().next().is_none() {
            return Err(Error::new(
                ErrorKind::CapabilityUnavailable,
                format!(
                    "codec resolved {:?} to a modality the orchestrator \
                     has no pipeline for",
                    document.resolved_extension(),
                ),
            ));
        }

        // Record what each entity's policy pick would be, so the
        // returned pending report answers "what happens to this, and why"
        // before a reviewer decides anything. Purely additive: it
        // appends Selected events and redacts nothing.
        //
        // A failure here does not fail the analyze. The pass's
        // policies compiled above, so all that can fail is building
        // an operator, and `anonymize` builds the same ones and does
        // fail. The keyless `HmacHash` case is the common one: the
        // request supplies its key at anonymize, so refusing to
        // analyze would deny the caller detections over a redaction
        // they have not asked for yet, and report the same fault
        // twice. The observable signal is a pending report carrying no
        // `Selected` events.
        let removed = removals(&report, pass.catalog());
        let _: Result<()> = self.provider().record_picks(&pass, &removed, &mut report);

        Ok(AnalyzedDocument {
            pending: PendingReport {
                report,
                source,
                replay: Replay::from(request),
            },
            artifacts,
        })
    }
}

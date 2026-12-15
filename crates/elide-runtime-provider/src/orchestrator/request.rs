//! [`RequestContext`]: what one request supplies beyond its policies.
//!
//! A [`Provider`] holds what a deployment decides once. This holds what the
//! *caller* decides, per request, and it is separate for the same reason: one
//! engine serves many callers, so anything belonging to the caller cannot sit
//! on the provider.
//!
//! Five things have that shape today: what the caller asserts about the
//! document ([`DocumentContext`]), how its bytes decode ([`CodecParams`]), what
//! becomes of its hidden content ([`HiddenContentPolicy`]), which recognizers
//! run ([`ComponentSelection`]), and the vocabulary it introduces
//! ([`Recognition`]). Each is recorded onto the pending report, because
//! anonymize must recognize against the same vocabulary and decode to the same
//! bytes analyze did.
//!
//! The cryptographic key has the same shape — it belongs to whoever asked for
//! redaction, not to the process serving them — but it is not here. Analyze
//! runs no keyed operator, so the key is supplied at anonymize, where the
//! operators run, and is never recorded: it is a secret.
//!
//! Anything else with that shape belongs here too — a per-tenant pseudonym
//! vault, a caller-supplied surrogate seed, a request deadline. The test is
//! whether two callers sharing one provider could disagree about it; if they
//! could, it is not deployment configuration.
//!
//! `correlation_id` is deliberately *not* here. Every call already takes a
//! `Document`, and that is where it lives: one id, on the thing it identifies.
//!
//! [`Provider`]: crate::Provider

use elide::content::{ContentCategory, ContentDisposition, HiddenContentPolicy};
use elide_runtime_core::DocumentContext;
use elide_runtime_governance::recognition::Recognition;

use super::CodecParams;
use crate::detect::ComponentSelection;

/// What one request supplies beyond its policies.
///
/// Empty by default: a caller asserting nothing about the document, wanting the
/// codec's own behavior, the runtime's hidden-content policy, every available
/// recognizer, and only the shipped vocabulary passes [`RequestContext::new`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct RequestContext {
    /// What the caller asserts about the document: languages, jurisdictions,
    /// free-form classification.
    ///
    /// Drives recognition. Recorded onto the pending report so anonymize
    /// compiles against the same vocabulary analyze used.
    pub context: DocumentContext,
    /// How the document's bytes decode.
    ///
    /// Recorded onto the pending report so anonymize decodes identically:
    /// entity offsets are stored against the first decode.
    pub codec: CodecParams,
    /// What becomes of each class of the document's hidden content: stripped
    /// at decode, scanned like its body, or flagged for review.
    ///
    /// Defaults to flagging metadata (properties, custom data, transport
    /// headers) and collaboration (comments, revisions, annotations), and
    /// stripping the rest. A flagged item is an entity whatever the catalog
    /// declares, so analyze lists every one, marked sensitive or not, and a
    /// reviewer decides what goes. Content a format cannot keep is stripped
    /// whatever is asked, and so is what elide never keeps: anything that
    /// runs, a signature, a credential, and content no codec reads.
    ///
    /// elide records it on the report, under the document's digest, so
    /// anonymize decodes under it again from there and cannot decode under
    /// another.
    pub hidden_content_policy: HiddenContentPolicy,
    /// Which of the available recognizers this request runs.
    ///
    /// Empty by default, meaning every recognizer the caller has available.
    /// Narrowing only: a request cannot reach a component the engine's
    /// availability withholds, and asking for one is refused rather than
    /// ignored.
    ///
    /// Analyze's alone: anonymize runs no recognizer, so the pending report
    /// does not record it.
    pub selection: ComponentSelection,
    /// Vocabularies this request introduces beyond the shipped set: labels, and
    /// how to find them.
    ///
    /// A slice for the same reason policies are one — a caller composes them
    /// from several sources (a tenant's standing vocabulary, a per-document
    /// addition) without flattening by hand. They merge into one catalog, so
    /// which entry carries a label does not matter.
    ///
    /// Here rather than on a policy because detection vocabulary is
    /// request-wide: the engine unions every policy's labels into one catalog
    /// before a recognizer runs. A policy decides what *happens* to sensitive
    /// data; this decides what the engine can *find*.
    ///
    /// Recorded onto the pending report for the same reason `codec` is. If
    /// anonymize compiled against a narrower vocabulary than analyze detected
    /// with, a custom-label entity would be found and then silently not
    /// redacted.
    pub recognition: Vec<Recognition>,
}

impl Default for RequestContext {
    fn default() -> Self {
        Self {
            context: DocumentContext::default(),
            codec: CodecParams::default(),
            hidden_content_policy: HiddenContentPolicy::default()
                .with_category(ContentCategory::Metadata, ContentDisposition::Flag)
                .with_category(ContentCategory::Collaboration, ContentDisposition::Flag),
            selection: ComponentSelection::default(),
            recognition: Vec::new(),
        }
    }
}

impl RequestContext {
    /// A context supplying nothing, the starting point for the builders below.
    ///
    /// `#[non_exhaustive]` means a caller constructs one this way rather than
    /// with a struct literal, so a field added later does not break them.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The same context, asserting `context` about the document.
    #[must_use]
    pub fn with_context(mut self, context: DocumentContext) -> Self {
        self.context = context;
        self
    }

    /// The same context, running only the selected recognizers.
    #[must_use]
    pub fn with_selection(mut self, selection: ComponentSelection) -> Self {
        self.selection = selection;
        self
    }

    /// The same context, decoding under `codec` rather than the defaults.
    #[must_use]
    pub fn with_codec(mut self, codec: CodecParams) -> Self {
        self.codec = codec;
        self
    }

    /// The same context, treating the document's hidden content as `policy`
    /// says rather than as the runtime's default.
    #[must_use]
    pub fn with_hidden_content_policy(mut self, policy: HiddenContentPolicy) -> Self {
        self.hidden_content_policy = policy;
        self
    }

    /// The same context, also detecting these vocabularies' labels.
    ///
    /// Adds to the vocabularies already set, as the policy builders add to
    /// their scopes and rules.
    #[must_use]
    pub fn with_recognition(mut self, recognition: impl IntoIterator<Item = Recognition>) -> Self {
        self.recognition.extend(recognition);
        self
    }
}

//! [`DocumentContext`]: what a caller asserts about a document,
//! from analyze through anonymize.
//!
//! One type for both ends of the round trip: a caller passes it to
//! analyze, and the audit carries it back, so anonymize compiles
//! against exactly what analyze was asked for.
//!
//! Mirrors elide's own [`Scope`]: `languages` and `countries` flat
//! and typed, free-form classification strings nested under
//! [`metadata`]. Three of `Scope`'s fields are deliberately absent.
//! The label catalog is policy-owned, re-derived from the policy set
//! on every call. The correlation id belongs to the document, which
//! every call already takes. How the document *decodes* is the
//! provider's `CodecParams`, because that feeds the codec rather
//! than recognition.
//!
//! [`Scope`]: elide::recognition::Scope
//! [`metadata`]: DocumentContext::metadata

use elide::primitive::{CountryCode, LanguageTag};
use elide::recognition::ScopeMetadata;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a caller asserts about the document being processed.
///
/// Everything defaults to empty, so a caller asserting nothing
/// passes [`DocumentContext::default`] and lets the recognizers use
/// their own defaults.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(
    description = "What a caller asserts about the document being processed. \
    Every field defaults to empty, so a caller asserting nothing leaves it out and lets \
    the recognizers use their own defaults."
)]
pub struct DocumentContext {
    /// Languages the caller asserts the document is in.
    ///
    /// Recognizers that take a language hint use it; the
    /// language-detection enricher fills the gap when this is
    /// empty.
    ///
    /// Bare tags, each an assertion: authoritative, so the enricher
    /// skips detection rather than second-guessing it. A detected
    /// claim is the enricher's to write, not a request's to supply,
    /// and a tag cannot express one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<LanguageTag>,
    /// Jurisdictions the caller asserts apply.
    ///
    /// Read by policy predicates that vary by jurisdiction, so a
    /// rule can act on a document from one country and not another.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub countries: Vec<CountryCode>,
    /// Free-form request context: document tags, request purpose, and
    /// output audience.
    ///
    /// Its shape is elide's [`ScopeMetadata`].
    #[serde(skip_serializing_if = "ScopeMetadata::is_empty")]
    pub metadata: ScopeMetadata,
}

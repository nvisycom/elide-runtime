//! [`CustomMatcher`]: how a caller's own label gets detected.
//!
//! A request introduces labels elide does not ship via [`custom`].
//! That declares the *vocabulary* — what the thing is called — and
//! nothing more: no recognizer looks for it, so the label is
//! scoped, rules target it, and it never matches. A matcher is the
//! other half, saying how to find it.
//!
//! The split mirrors elide's own: a `Label` is identity, a
//! `Regex`/`Dictionary` is detection. Keeping them apart also
//! leaves room for several matchers per label.
//!
//! [`custom`]: super::Recognition::custom

use elide::entity::LabelRef;
use elide::primitive::Confidence;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The score a matcher stamps when it does not say.
///
/// Above the shipped patterns' bulk (0.2–0.5) and above
/// [`Confidence::BASELINE`], so a deliberate custom matcher clears
/// the default filter and usually wins an overlap against a
/// generic built-in. Below the validated high-precision patterns
/// (0.95–0.98) and below [`Confidence::MAX`], which is what a
/// *human* assertion carries.
///
/// Reconciliation keeps the higher-confidence entity, so this
/// decides who wins: a matcher that should outrank a Luhn-checked
/// card has to say so explicitly.
fn default_confidence() -> Confidence {
    Confidence::clamped(0.6)
}

/// How to detect one caller-authored label.
///
/// Names a label the same request declares in [`custom`]. A
/// matcher for a shipped built-in is rejected: elide already
/// detects those, and two definitions for one label would race in
/// reconciliation.
///
/// [`custom`]: super::Recognition::custom
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CustomMatcher {
    /// The label this detects, which the request must declare in
    /// [`custom`](super::Recognition::custom).
    pub label: LabelRef,
    /// Human-readable name, which the audit records as the entity's
    /// recognizer.
    ///
    /// A trail can then tell a caller's matcher from a shipped pattern.
    pub name: String,
    /// Score stamped on every match, defaulting to `0.6`.
    ///
    /// Reconciliation keeps the higher-confidence entity when two
    /// detections overlap, so this is what decides whether a
    /// custom match beats a built-in one covering the same span.
    #[serde(default = "default_confidence")]
    #[schemars(with = "f32")]
    pub confidence: Confidence,
    /// What to match on: a pattern or a list of terms, tagged by
    /// `kind`.
    ///
    /// The wire form is `{ "kind": "pattern", "pattern": "..." }` or
    /// `{ "kind": "terms", "terms": [...] }`. Nested rather than
    /// flattened into the matcher, so a matcher rejects a field it does
    /// not know.
    pub match_on: MatchOn,
}

/// What a [`CustomMatcher`] scans for: a regular expression or a list
/// of terms.
///
/// An enum rather than two optional fields, so "neither supplied"
/// cannot be expressed: a matcher that matches nothing would be
/// accepted, scoped, and silently never fire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(
    description = "What a custom matcher scans for: a regular expression or a list \
    of terms. Exactly one of the two, so a matcher that matches nothing cannot be written."
)]
pub enum MatchOn {
    /// A regular expression over the decoded text.
    ///
    /// Compiled per request against a size limit. The `regex`
    /// crate does not backtrack, so a pathological pattern costs
    /// compile time rather than match time.
    ///
    /// The whole match is the entity, unless the expression has a
    /// capture group named `entity`: then only that group is, and the
    /// rest must be present but stays visible, as in
    /// `badge:\s*(?P<entity>\d{5})`. A match where that group is
    /// absent or empty reports nothing, so `(?P<entity>...)?` can miss
    /// what the rest of the expression matched.
    #[schemars(
        description = "A regular expression over the decoded text. Compiled per \
        request against a size limit, and matched without backtracking, so a pathological \
        pattern costs compile time rather than match time.\n\n\
        The whole match is the entity, unless the expression has a capture group named \
        `entity`: then only that group is, and the rest must be present but stays visible, \
        as in `badge:\\s*(?P<entity>\\d{5})`. A match where that group is absent or empty \
        reports nothing."
    )]
    Pattern {
        /// The expression, in `regex` crate syntax.
        #[schemars(
            description = "The expression, in RE2-style syntax: no lookaround and no \
            backreferences."
        )]
        pattern: String,
    },
    /// A literal term list, matched whole-word.
    ///
    /// For the vocabulary a regex describes badly: client names,
    /// internal codenames, a fixed roster of identifiers.
    Terms {
        /// The literals to scan for.
        terms: Vec<String>,
    },
}

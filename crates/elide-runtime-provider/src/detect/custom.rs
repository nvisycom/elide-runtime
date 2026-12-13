//! User-supplied patterns: compiling what a request declares into one
//! recognizer.
//!
//! What a matcher may declare is governance's, checked when the request's
//! catalog compiles. What is left here is the one bound only a compile can
//! enforce: how large each caller-supplied regex may grow.

use std::sync::Arc;

use elide::detection::Analyzer;
use elide::modality::TextRecognizable;
use elide::recognition::Recognizer;
use elide::recognition::pattern::{
    Dictionary, Pattern, PatternRecognizer, PatternRecognizerBuilder, RegexBudget, Scoring, Term,
    Variant,
};
use elide::{Error, ErrorKind, Result};
use elide_runtime_governance::recognition::{CustomMatcher, MatchOn, Recognition};

use super::pattern::pattern_with_limits;

/// Compiled-size budget for one caller-supplied regex.
///
/// The `regex` crate does not backtrack, so a pathological pattern costs
/// compile time and memory rather than match time. This bounds the compile.
///
/// Applied as elide's per-variant NFA budget, not to the shared union: this is
/// a bound on what one caller-supplied pattern may compile to.
///
/// 256 KiB is not as generous as it reads. A compiled automaton has a fixed
/// floor — `\d{3}-\d{4}`, about as simple as a useful pattern gets, needs
/// roughly 64 KiB — so this allows perhaps 4x the simplest case rather than
/// orders of magnitude. Lowering it much would start refusing ordinary
/// patterns.
const MAX_REGEX_BYTES: usize = 256 * 1024;

/// Compile every matcher `recognition` declares into one recognizer, or none
/// when it declares no matchers.
///
/// Once per request: every text-bearing analyzer attaches the same recognizer,
/// so compiling it per modality would repeat the work.
///
/// # Errors
///
/// Returns [`Configuration`] if a regex is invalid or compiles past
/// [`MAX_REGEX_BYTES`], or if a pattern or dictionary does not build.
///
/// [`Configuration`]: ErrorKind::Configuration
pub(crate) fn compile_custom(
    recognition: &[Recognition],
) -> Result<Option<Arc<PatternRecognizer>>> {
    let mut matchers = recognition.iter().flat_map(|r| &r.matchers).peekable();
    if matchers.peek().is_none() {
        return Ok(None);
    }
    // Per-variant, not the union: this recognizer holds only
    // caller-supplied patterns, so the budget that matters is what
    // one of them may compile to. NFA only: the cap rejects a
    // pathological source at build, while the lazy-DFA cache is a
    // match-time working set that throttling would only slow.
    let mut builder = pattern_with_limits(PatternRecognizer::builder())
        .with_variant_budget(RegexBudget::nfa(MAX_REGEX_BYTES));
    for matcher in matchers {
        builder = extend(builder, matcher)?;
    }
    Ok(Some(Arc::new(builder.build()?)))
}

/// Attach the request's compiled matchers, if it declared any.
pub(super) fn attach_custom<M>(
    analyzer: Analyzer<M>,
    custom: Option<&Arc<PatternRecognizer>>,
) -> Analyzer<M>
where
    M: TextRecognizable,
    PatternRecognizer: Recognizer<M> + 'static,
{
    match custom {
        Some(recognizer) => analyzer.with_recognizer(Arc::clone(recognizer)),
        None => analyzer,
    }
}

/// Add one matcher to the recognizer being built.
fn extend(
    builder: PatternRecognizerBuilder,
    matcher: &CustomMatcher,
) -> Result<PatternRecognizerBuilder> {
    match &matcher.match_on {
        MatchOn::Pattern { pattern } => {
            let variant = Variant::new(pattern.clone())
                .map_err(|err| invalid(matcher, &format!("its regex is invalid: {err}")))?
                .with_score(matcher.confidence);
            let pattern = Pattern::builder()
                .with_name(matcher.name.clone())
                .with_labels(vec![matcher.label.clone()])
                .with_variants(vec![variant])
                .build()
                .map_err(|err| invalid(matcher, &format!("it does not build: {err}")))?;
            Ok(builder.with_pattern(pattern))
        }
        MatchOn::Terms { terms } => {
            let dictionary = Dictionary::builder()
                .with_name(matcher.name.clone())
                .with_labels(vec![matcher.label.clone()])
                .with_terms(terms.iter().map(Term::new).collect::<Vec<_>>())
                .with_scoring(Scoring::Uniform(matcher.confidence))
                .build()
                .map_err(|err| invalid(matcher, &format!("it does not build: {err}")))?;
            Ok(builder.with_dictionary(dictionary))
        }
    }
}

/// A matcher refused for `why`.
fn invalid(matcher: &CustomMatcher, why: &str) -> Error {
    Error::new(
        ErrorKind::Configuration,
        format!("custom matcher `{}` is rejected: {why}", matcher.name),
    )
}

#[cfg(test)]
mod tests {
    use elide::entity::{Label, LabelRef};
    use elide::primitive::Confidence;
    use elide_runtime_governance::recognition::MatchOn;

    use super::*;

    /// A request declaring one custom label matched by `pattern`.
    fn request(pattern: &str) -> Vec<Recognition> {
        vec![Recognition {
            custom: vec![Label::new("probe_label", "Probe Label")],
            matchers: vec![CustomMatcher {
                label: LabelRef::new("probe_label"),
                name: "probe".to_owned(),
                confidence: Confidence::clamped(0.6),
                match_on: MatchOn::Pattern {
                    pattern: pattern.to_owned(),
                },
            }],
        }]
    }

    /// A caller-supplied regex that compiles past the budget is refused before
    /// detection starts.
    ///
    /// This covers *our* wiring rather than elide's budget: elide tests that
    /// `with_variant_budget` bounds a compile, but nothing upstream notices if
    /// this caller stops passing the budget, passes it to the union instead of
    /// per-variant, or drops the call in a refactor. Each of those compiles
    /// cleanly and silently removes the only bound between a request and an
    /// arbitrarily expensive compile on the request path.
    #[test]
    fn an_oversized_caller_pattern_is_refused() {
        // Bounded repetition over a wide class: the `regex` crate expands it
        // rather than backtracking, so the cost lands on compile size.
        // 128 classes, well past the ~48 where this budget starts refusing,
        // so the test does not turn flaky if elide's compiler shifts a little.
        let oversized = format!("(?:{}){{1,64}}", "[a-zA-Z0-9]".repeat(128));
        let recognition = request(&oversized);

        let err = elide_runtime_core::expect_err!(
            compile_custom(&recognition),
            "a pattern over the compile budget must not compile"
        );

        assert_eq!(err.kind(), ErrorKind::Configuration);
    }

    /// An ordinary pattern compiles, so the budget is not refusing everything.
    #[test]
    fn an_ordinary_caller_pattern_compiles() {
        let recognition = request(r"\d{3}-\d{4}");

        assert!(
            compile_custom(&recognition).is_ok_and(|custom| custom.is_some()),
            "a trivial pattern compiles under the budget",
        );
    }

    /// A request declaring no matchers compiles to no recognizer.
    #[test]
    fn no_matchers_compile_to_nothing() {
        assert!(compile_custom(&[]).is_ok_and(|custom| custom.is_none()));
    }
}

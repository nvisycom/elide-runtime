//! The pattern recognizers elide ships, built once and shared.

use std::sync::{Arc, LazyLock};

use elide::detection::Analyzer;
use elide::modality::TextRecognizable;
use elide::recognition::Recognizer;
use elide::recognition::pattern::{PatternRecognizer, PatternRecognizerBuilder};

const MAX_DICTIONARY_TERM_COUNT: usize = 100_000;

/// Aggregate byte budget across every shipped dictionary's terms.
const MAX_DICTIONARY_TERM_BYTES: usize = 8 * 1024 * 1024;

/// The built-in pattern recognizer, compiled once for the process.
///
/// Building one compiles the whole shipped regex set — around 50 ms — and the
/// result depends on nothing per-request: the same patterns, dictionaries and
/// limits every time. [`attach_pattern`] runs once per modality per request, so
/// building it there would cost every request a few hundred milliseconds of
/// regex compilation before reading a byte of the document.
///
/// Shared rather than cloned: `PatternRecognizer` owns compiled automata and is
/// not `Clone`, but an `Arc` is itself a `Recognizer`, so every analyzer
/// attaches the same instance.
///
/// The build takes no caller input — the patterns, dictionaries and limits are
/// all compiled-in constants — so a failure means the shipped set is broken,
/// which no deployment can act on and every request would hit. It panics rather
/// than threading an error no caller can handle.
static BUILTIN_PATTERNS: LazyLock<Arc<PatternRecognizer>> = LazyLock::new(|| {
    let builder = pattern_with_limits(PatternRecognizer::builder())
        .with_builtin_patterns()
        .with_builtin_dictionaries();
    Arc::new(
        builder
            .build()
            .expect("the shipped builtin patterns compile"),
    )
});

/// Attach the built-in [`PatternRecognizer`], which raises a match's confidence
/// when one of its rule's context keywords is nearby.
pub(super) fn attach_pattern<M>(analyzer: Analyzer<M>) -> Analyzer<M>
where
    M: TextRecognizable,
    PatternRecognizer: Recognizer<M> + 'static,
{
    analyzer.with_recognizer(Arc::clone(&BUILTIN_PATTERNS))
}

/// Attach the caller's own matchers, compiled fresh for this request.
///
/// The built-in recognizer is shared and never varies; these do, so they are
/// their own recognizer built per call. A request declaring no matchers builds
/// nothing and pays nothing.
///
/// # Errors
///
/// Returns [`Configuration`] when a matcher names a label its policy does not
/// declare, names a shipped built-in, exceeds a limit, or carries a regex that
/// does not compile.
///
/// [`Configuration`]: elide::ErrorKind::Configuration
pub(super) fn pattern_with_limits(builder: PatternRecognizerBuilder) -> PatternRecognizerBuilder {
    builder
        .with_term_count_limit(MAX_DICTIONARY_TERM_COUNT)
        .with_term_bytes_limit(MAX_DICTIONARY_TERM_BYTES)
}

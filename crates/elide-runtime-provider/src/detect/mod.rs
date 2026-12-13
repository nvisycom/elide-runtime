//! Recognition: which entities to find, and how.
//!
//! Split by what a component does. A **recognizer** produces entities; an
//! **enricher** produces the context recognizers read, running before them to
//! stamp a language hint, OCR'd text layout, or audio transcript segments onto
//! the request.
//!
//! One module per kind of backend turns the deployment's lineups — which NER
//! models, which LLM providers, which OCR and STT engines — into recognizers
//! and enrichers, and [`analyzers`] assembles them into an [`Analyzer`] per
//! modality. What a lineup may declare is the deployment crate's; this is the
//! code that reads it.
//!
//! Mirrors the crate's redaction side, which does the same for the other
//! direction: where recognition finds entities, redaction hides them.
//!
//! Scope is **not** per-modality: [`Scope`] is modality-free and is built once
//! in the orchestrator builder, then attached to the [`Orchestrator`] via
//! [`Orchestrator::with_scope`].
//!
//! ## Per-modality coverage
//!
//! Pattern recognition covers the shipped patterns and the request's own
//! matchers.
//!
//! | Modality | Pattern | NER | LLM | Enricher |
//! |----------|---------|-----|-----|----------|
//! | Text     | yes     | yes | yes | language |
//! | Tabular  | yes     | yes | no upstream `LlmModality` impl | language |
//! | Image    | yes     | yes | yes | OCR, language |
//! | Audio    | yes     | yes | no upstream `LlmModality` impl | STT, language |
//! | Metadata | yes     | yes | no upstream `LlmModality` impl | language |
//!
//! [`Scope`]: elide::recognition::Scope
//! [`Analyzer`]: elide::detection::Analyzer
//! [`Orchestrator`]: elide::Orchestrator
//! [`Orchestrator::with_scope`]: elide::Orchestrator::with_scope

mod custom;
mod decorate;
mod enrich;
mod layer;
mod llm;
mod modality;
mod ner;
mod pattern;

use elide::modality::audio::Audio;
use elide::modality::image::Image;
use elide::modality::metadata::Metadata;
use elide::modality::tabular::Tabular;
use elide::modality::text::Text;
use elide::{Orchestrator, Result};
pub(crate) use elide_runtime_deployment::component::{
    AttachTo, ComponentSelection, LlmSource, OcrBackend, SttBackend,
};
use elide_runtime_governance::recognition::Recognition;

pub(crate) use self::custom::compile_custom;
use self::modality::{
    compile_audio, compile_image, compile_metadata, compile_tabular, compile_text,
};
use crate::compile::Compile;
use crate::orchestrator::ProviderInner;

/// An [`Orchestrator`] that can analyze any of the four modalities, built from
/// the deployment's `recognizers` and `enrichers`.
///
/// The whole recognition side in one call: the caller supplies the lineups and
/// gets back something ready to analyze. How a lineup becomes an [`Analyzer`] —
/// which backends attach in which order, and what each modality supports —
/// stays in this module.
///
/// Only the analyzer half is set. Redaction is the other direction and arrives
/// per request as policies, so `with_analyzer` leaves each anonymizer at its
/// default rather than building four that go unused.
///
/// The caller adds what is not recognition's business: a [`FormatRegistry`] for
/// decoding container parts, and the per-request [`Scope`]. Both belong to the
/// request or the codec layer, where these lineups are per deployment.
///
/// # Errors
///
/// Returns [`Configuration`] if a backend cannot be built from its config, or
/// if an enricher lineup names more than one entry — elide attaches at most one
/// per analyzer.
///
/// [`Analyzer`]: elide::detection::Analyzer
/// [`FormatRegistry`]: elide::codec::FormatRegistry
/// [`Scope`]: elide::recognition::Scope
/// [`Configuration`]: elide::ErrorKind::Configuration
pub(crate) fn analyzers(
    provider: &ProviderInner,
    recognition: &[Recognition],
    selection: &ComponentSelection,
) -> Result<Orchestrator> {
    let cx = Compile::new(provider, recognition, selection);
    let resolved = cx.resolve()?;

    Ok(Orchestrator::new()
        .with_analyzer::<Text>(compile_text(&resolved)?)
        .with_analyzer::<Tabular>(compile_tabular(&resolved)?)
        .with_analyzer::<Image>(compile_image(&resolved)?)
        .with_analyzer::<Audio>(compile_audio(&resolved)?)
        .with_analyzer::<Metadata>(compile_metadata(&resolved)?))
}

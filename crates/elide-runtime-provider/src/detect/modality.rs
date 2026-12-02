//! Per-modality [`Analyzer`] compile functions.
//!
//! One function per modality: each picks the recognizers and
//! enrichers the modality supports and rejects the rest at
//! compile time (e.g. OCR on text, LLM on tabular). Every
//! compile fn consults the deployment's NER lineup;
//! [`compile_text`] and [`compile_image`] also consult the LLM
//! lineup. The
//! language-detection enricher always attaches to text; OCR and
//! STT enrichers attach when their per-modality backend is wired
//! on the engine.
//!
//! Non-text methods are gated on their modality's feature.
//!
//! [`Analyzer`]: elide::detection::Analyzer

use elide::Result;
use elide::detection::Analyzer;
use elide::modality::audio::Audio;
use elide::modality::image::Image;
use elide::modality::metadata::Metadata;
use elide::modality::tabular::Tabular;
use elide::modality::text::Text;

use super::custom::attach_custom;
use super::enrich::{attach_language, attach_ocr, attach_stt};
use super::layer::attach_dedup;
use super::llm::attach_llm_lineup;
use super::ner::attach_ner_lineup;
use super::pattern::attach_pattern;
use crate::compile::Resolved;
use crate::detect::AttachTo;

/// Compile a text-modality [`Analyzer`].
///
/// Text supports the full recognizer set: Pattern, NER, and LLM.
/// Every wired NER and LLM recognizer whose modality list
/// contains `Text` attaches. Language detection always attaches.
pub(crate) fn compile_text(resolved: &Resolved<'_>) -> Result<Analyzer<Text>> {
    let mut analyzer = Analyzer::<Text>::new();

    analyzer = attach_language(analyzer, resolved.lingua())?;
    analyzer = attach_pattern(analyzer);
    analyzer = attach_custom(analyzer, resolved.custom.as_ref());
    analyzer = attach_ner_lineup(analyzer, &resolved.ner)?;
    analyzer = attach_llm_lineup(analyzer, &resolved.llm, AttachTo::Text)?;

    Ok(attach_dedup(analyzer))
}

/// Compile a tabular-modality [`Analyzer`].
///
/// Tabular runs Pattern and NER over each cell's text (cells
/// are `TextRecognizable`). Language detection attaches for the
/// same reason it does on text: the recognizers downstream are
/// language-scoped, so a cell would otherwise be analyzed with no
/// language while the same value in a `.txt` had one. LLM has no
/// `LlmModality` impl for Tabular in elide today.
pub(crate) fn compile_tabular(resolved: &Resolved<'_>) -> Result<Analyzer<Tabular>> {
    let mut analyzer = Analyzer::<Tabular>::new();

    analyzer = attach_language(analyzer, resolved.lingua())?;
    analyzer = attach_pattern(analyzer);
    analyzer = attach_custom(analyzer, resolved.custom.as_ref());
    analyzer = attach_ner_lineup(analyzer, &resolved.ner)?;

    Ok(attach_dedup(analyzer))
}

/// Compile an image-modality [`Analyzer`].
///
/// Image is the fullest non-text modality: Pattern and NER run
/// over the OCR'd text (the OCR enricher stamps a `Layout` onto
/// the recognizer artifacts upstream), language detection reads
/// that same text, and LLM is available
/// image-natively for vision-language models. The OCR enricher
/// attaches when the deployment wired one via
/// its `Deployment`.
///
pub(crate) fn compile_image(resolved: &Resolved<'_>) -> Result<Analyzer<Image>> {
    let mut analyzer = Analyzer::<Image>::new();

    if let Some(ocr) = resolved.ocr {
        analyzer = attach_ocr(analyzer, ocr, resolved)?;
    }

    // After OCR: image text lives in the artifacts the OCR
    // enricher stamps, so detection reads an empty string until it
    // has run.
    analyzer = attach_language(analyzer, resolved.lingua())?;
    analyzer = attach_pattern(analyzer);
    analyzer = attach_custom(analyzer, resolved.custom.as_ref());
    analyzer = attach_ner_lineup(analyzer, &resolved.ner)?;
    analyzer = attach_llm_lineup(analyzer, &resolved.llm, AttachTo::Image)?;

    Ok(attach_dedup(analyzer))
}

/// Compile an audio-modality [`Analyzer`].
///
/// Audio runs Pattern, NER, and language detection over the
/// transcript text. The STT enricher stamps `TranscriptSegment`s
/// onto the recognizer artifacts before recognition; it attaches
/// when the deployment configured one, and
/// without it the transcript is empty so language detection is a
/// no-op. LLM has no `LlmModality` impl for Audio in elide today.
///
pub(crate) fn compile_audio(resolved: &Resolved<'_>) -> Result<Analyzer<Audio>> {
    let mut analyzer = Analyzer::<Audio>::new();

    if let Some(stt) = resolved.stt {
        analyzer = attach_stt(analyzer, stt)?;
    }

    // After STT, for the same reason as image: the transcript is an
    // artifact, so language detection reads nothing before it lands.
    analyzer = attach_language(analyzer, resolved.lingua())?;
    analyzer = attach_pattern(analyzer);
    analyzer = attach_custom(analyzer, resolved.custom.as_ref());
    analyzer = attach_ner_lineup(analyzer, &resolved.ner)?;

    Ok(attach_dedup(analyzer))
}

/// Compile a metadata-modality [`Analyzer`].
///
/// Reads each metadata field's value, which elide hands recognizers
/// as text: Pattern, custom matchers and NER, the lineup tabular
/// cells get, for the same reason. A finding marks the field holding
/// it sensitive, so analyze can show it and anonymize removes it.
///
/// The fields themselves are not this analyzer's to find: decode
/// makes every field its format labels an entity, beside whatever
/// this adds.
pub(crate) fn compile_metadata(resolved: &Resolved<'_>) -> Result<Analyzer<Metadata>> {
    let mut analyzer = Analyzer::<Metadata>::new();

    analyzer = attach_language(analyzer, resolved.lingua())?;
    analyzer = attach_pattern(analyzer);
    analyzer = attach_custom(analyzer, resolved.custom.as_ref());
    analyzer = attach_ner_lineup(analyzer, &resolved.ner)?;

    Ok(attach_dedup(analyzer))
}

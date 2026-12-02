//! LLM recognizers, one per configured component.

use elide::Result;
use elide::detection::Analyzer;
use elide::recognition::llm::LlmRecognizer;
#[cfg(feature = "mocks")]
use elide::recognition::llm::backend::MockBackend as MockLlmBackend;
use elide::recognition::llm::backend::{LlmBackend, LlmModality, RigBackend, RigConfig};
use elide::recognition::llm::prompt::{DefaultPrompt, Prompt};
use elide::recognition::llm::provider::Provider;
use elide_runtime_deployment::component::{Component, LlmBackend as LlmBackendConfig};

use crate::detect::{AttachTo, LlmSource};

pub(super) fn attach_llm_lineup<M>(
    mut analyzer: Analyzer<M>,
    llm: &[&Component<LlmBackendConfig>],
    modality: AttachTo,
) -> Result<Analyzer<M>>
where
    M: LlmModality,
    RigBackend<M>: LlmBackend<Modality = M>,
    DefaultPrompt: Prompt<M>,
{
    for recognizer in llm {
        if !recognizer.backend.modalities.contains(&modality) {
            continue;
        }
        analyzer = attach_llm_one(analyzer, recognizer)?;
    }
    Ok(analyzer)
}

fn attach_llm_one<M>(
    analyzer: Analyzer<M>,
    spec: &Component<LlmBackendConfig>,
) -> Result<Analyzer<M>>
where
    M: LlmModality,
    RigBackend<M>: LlmBackend<Modality = M>,
    DefaultPrompt: Prompt<M>,
{
    // The recognizer carries its backend as a type parameter, so the
    // mock and the rig-backed sources are distinct types and each
    // attaches its own recognizer.
    let provider = match &spec.backend.source {
        #[cfg(feature = "mocks")]
        LlmSource::Mock => {
            return Ok(analyzer.with_recognizer(
                LlmRecognizer::with_default(MockLlmBackend::default())
                    .with_name(spec.name.to_string()),
            ));
        }
        LlmSource::OpenAi(p) => Provider::OpenAi(p.clone()),
        LlmSource::Anthropic(p) => Provider::Anthropic(p.clone()),
        LlmSource::Gemini(p) => Provider::Gemini(p.clone()),
        LlmSource::Ollama(p) => Provider::Ollama(p.clone()),
    };
    let backend = RigBackend::new(provider, RigConfig::default())?;
    Ok(analyzer
        .with_recognizer(LlmRecognizer::with_default(backend).with_name(spec.name.to_string())))
}

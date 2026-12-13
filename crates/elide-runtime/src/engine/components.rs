//! What an engine has registered, as a caller may see it: each component's
//! name, tags and backend kind, and none of its connection details or
//! credentials.

use elide_runtime_provider::deployment::component::{Backend, Component};
use hipstr::HipStr;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One registered recognizer or enricher, as a caller may see it.
///
/// Carries what a request's selection matches on, the name and the tags, and
/// which kind of backend it runs. The backend's endpoint and credentials stay
/// in the deployment.
///
/// Owned rather than borrowing from the engine, so a caller can keep it past
/// the borrow that produced it; [`HipStr`] makes the clone cheap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "One registered recognizer or enricher, as a caller may see it: \
    the name and tags a request's selection matches on, and which kind of backend it runs. \
    The backend's endpoint and credentials stay in the deployment."
)]
pub struct RegisteredComponent {
    /// The component's name: what a request's selection names it by.
    #[schemars(with = "String")]
    pub name: HipStr<'static>,
    /// The groupings the deployment tagged it with, to select it by.
    ///
    /// They are what a request's selection and the deployment's availability
    /// match on besides the name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(with = "Vec<String>")]
    pub tags: Vec<HipStr<'static>>,
    /// The kind of backend it runs, as the deployment names it: `bento`,
    /// `openai`, `deepgram`, and so on.
    #[schemars(with = "String")]
    pub provider: HipStr<'static>,
}

impl<B: Backend> From<&Component<B>> for RegisteredComponent {
    fn from(component: &Component<B>) -> Self {
        Self {
            name: component.name.clone(),
            tags: component.tags.clone(),
            provider: HipStr::from(component.backend.provider()),
        }
    }
}

/// Every recognizer and enricher an [engine] has registered, each lineup in
/// configuration order.
///
/// One value rather than four accessors: a caller listing what an engine can do
/// wants the whole picture. Serializable so a host can return it from an
/// introspection endpoint directly.
///
/// [engine]: crate::Engine
#[derive(
    Debug,
    Clone,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    JsonSchema
)]
#[schemars(
    description = "Every recognizer and enricher the engine has registered, each \
    lineup in configuration order."
)]
pub struct RegisteredComponents {
    /// NER recognizers, in configuration order.
    pub ner: Vec<RegisteredComponent>,
    /// LLM recognizers, in configuration order.
    pub llm: Vec<RegisteredComponent>,
    /// OCR enrichers, in configuration order.
    pub ocr: Vec<RegisteredComponent>,
    /// STT enrichers, in configuration order.
    pub stt: Vec<RegisteredComponent>,
}

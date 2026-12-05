//! STT deployment configuration.
//!
//! Symmetric with the recognizer backends: the deployment operator
//! owns backend choice, connection details, and (future)
//! credentials. The request wire holds nothing about STT: every
//! audio-modality analyzer picks up the operator's STT enricher
//! automatically.
//!
//! ## Layout
//!
//! - [`Enrichers`] is the top-level bag, holding this lineup beside
//!   the OCR one.
//! - [`Component<SttBackend>`] declares one enricher instance: name
//!   (for the list-enrichers accessor) + backend selection with its
//!   per-kind fields flattened onto the wire.
//! - [`SttBackend`] is the discriminated backend enum: a
//!   self-hosted BentoML service, or Deepgram's hosted API under
//!   the `deepgram` feature.
//!
//! [`Component<SttBackend>`]: crate::component::Component
//! [`Enrichers`]: crate::component::Enrichers

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::component::Backend;

///
/// How a configured enricher talks to its STT backend.
///
/// Self-hosted BentoML, or Deepgram's hosted API when the consuming
/// crate enables the `deepgram` feature. The `Mock` variant exists
/// only under `mocks`, so the wire rejects `kind = "mock"` in
/// production builds.
#[derive(Clone, PartialEq)]
#[derive(Serialize, Deserialize, JsonSchema)]
// Denies unknown fields even though `Component` flattens this:
// the attribute is refused on the *outer* struct (the flattened
// fields reach it first and look unknown), but on the enum itself
// it catches a misspelled backend key -- `zero_retenton` for
// `zero_retention` -- which would otherwise be dropped, leaving a
// deployment believing it asked for something it did not.
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(
    description = "How a configured enricher talks to its STT backend: a self-hosted BentoML service, \
    or Deepgram's hosted API where the deployment's build includes it."
)]
pub enum SttBackend {
    /// A BentoML-hosted STT service, through the shared `elide-bentoml` client.
    ///
    /// The engine wires that client; each enricher's URL and model
    /// come from this variant.
    #[schemars(description = "A BentoML-hosted STT service, at the URL and with the \
        model given here.")]
    Bento {
        /// Base URL of the BentoML service.
        base_url: String,
        /// Model identifier the backend should target.
        model: String,
    },
    /// Deepgram's hosted transcription API.
    ///
    /// # Audio leaves your infrastructure
    ///
    /// Deepgram is a third-party service, and this enricher runs
    /// *before* redaction: it uploads the audio as received. Voice
    /// is biometric personal data, so for a recording carrying PHI
    /// or PII this is a disclosure to a processor, whatever the
    /// pipeline does downstream. Whether that is acceptable is a
    /// deployment policy question. Prefer [`Bento`] when it is not.
    ///
    /// A run that used this backend says so: its enricher stamps a
    /// `deepgram` model event onto the audit's usage, so a trail
    /// shows which transcriber saw the audio.
    ///
    /// [`Bento`]: Self::Bento
    #[cfg(feature = "deepgram")]
    #[cfg_attr(docsrs, doc(cfg(feature = "deepgram")))]
    Deepgram {
        /// Deepgram API key, held in the deployment's own config, never
        /// on the request wire.
        ///
        /// Read from configuration but never written back: the
        /// config type is `Serialize`, and a host that dumps its
        /// effective settings — a debug endpoint, a startup log, a
        /// crash report — would otherwise put the key in plaintext
        /// wherever that lands. Serializing a config therefore
        /// yields one that cannot be loaded as-is, which is the
        /// intended trade: a secret is supplied, not round-tripped.
        ///
        /// Wiped when the config drops. The backend built from it
        /// keeps its own copy.
        #[serde(skip_serializing)]
        #[schemars(with = "String")]
        api_key: zeroize::Zeroizing<String>,
        /// Base URL of the Deepgram API, overriding the SDK's
        /// default (`https://api.deepgram.com`).
        ///
        /// For a regional endpoint, or to point a test deployment
        /// at a local stand-in rather than the live service.
        ///
        /// Read from configuration but never written back, like
        /// [`api_key`](Self::Deepgram::api_key) beside it. A URL can
        /// carry its own credential — `https://user:pw@host` — and
        /// this type is `Serialize`, so a host dumping its
        /// effective settings would put that password wherever the
        /// dump lands. Not serializing it costs nothing: the key is
        /// already skipped, so a serialized config was never
        /// loadable as-is.
        #[serde(default, skip_serializing)]
        base_url: Option<String>,
        /// Ask Deepgram to label speakers.
        ///
        /// Off by default. A segment then carries the speaker
        /// Deepgram assigned its utterance, which a reviewer can
        /// use to tell participants apart — at the cost of one
        /// more inference about the people recorded.
        #[serde(default)]
        diarize: bool,
    },
    /// A no-op backend that emits no segments, for tests only.
    #[cfg(feature = "mocks")]
    #[cfg_attr(docsrs, doc(cfg(feature = "mocks")))]
    #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
    Mock,
}

/// Hand-written so the Deepgram backend's API key never reaches
/// a log. Everything else prints as the derive would.
impl fmt::Debug for SttBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bento { base_url, model } => f
                .debug_struct("Bento")
                .field("base_url", base_url)
                .field("model", model)
                .finish(),
            #[cfg(feature = "deepgram")]
            // `base_url` is redacted beside the key: a URL can
            // carry its own credential, and this is the rendering
            // a panic or a tracing line takes. `diarize` is not a
            // secret, so it prints as configured.
            Self::Deepgram { diarize, .. } => f
                .debug_struct("Deepgram")
                .field("api_key", &"***")
                .field("base_url", &"***")
                .field("diarize", diarize)
                .finish(),
            #[cfg(feature = "mocks")]
            Self::Mock => f.write_str("Mock"),
        }
    }
}

impl Backend for SttBackend {
    /// Provider slug for the list-enrichers accessor.
    fn provider(&self) -> &'static str {
        match self {
            Self::Bento { .. } => "bento",
            #[cfg(feature = "deepgram")]
            Self::Deepgram { .. } => "deepgram",
            #[cfg(feature = "mocks")]
            Self::Mock => "mock",
        }
    }
}

#[cfg(all(test, feature = "deepgram"))]
mod tests {
    use zeroize::Zeroizing;

    use super::SttBackend;

    /// A deployment names this backend on the wire as
    /// `kind = "deepgram"`, and `diarize` is optional there.
    ///
    /// The variant rename changed the tag a config must carry, and
    /// the tag is the only thing that selects a backend — a stale
    /// `"gladia"` has to be refused rather than silently matching
    /// something else. `diarize` defaults off because asking
    /// Deepgram to label speakers infers one more thing about the
    /// people recorded, so a config that says nothing must not get
    /// it.
    #[test]
    fn the_wire_selects_deepgram_by_tag_and_defaults_diarize_off() {
        let json = r#"{"kind":"deepgram","api_key":"sk-x"}"#;
        let backend: SttBackend = serde_json::from_str(json).expect("minimal config loads");
        let SttBackend::Deepgram {
            base_url, diarize, ..
        } = backend
        else {
            panic!("`kind = \"deepgram\"` must select the Deepgram backend");
        };
        assert!(!diarize, "diarization is opt-in, not the default");
        assert!(base_url.is_none(), "no base URL means the public endpoint");

        let opted_in = r#"{"kind":"deepgram","api_key":"sk-x","diarize":true}"#;
        let backend: SttBackend = serde_json::from_str(opted_in).expect("config loads");
        assert!(
            matches!(backend, SttBackend::Deepgram { diarize: true, .. }),
            "an explicit `diarize` must reach the backend",
        );

        // The tag this crate used to accept is now unknown, so a
        // config left behind by the old backend fails loudly.
        let stale = r#"{"kind":"gladia","api_key":"sk-x"}"#;
        assert!(
            serde_json::from_str::<SttBackend>(stale).is_err(),
            "a config naming the removed backend must be refused, not ignored",
        );
    }

    /// The key must not escape through *either* rendering: the
    /// hand-written `Debug` covers logs and panics, `skip_serializing`
    /// covers a host dumping its effective config. Restoring
    /// `#[derive(Debug)]` or dropping the attribute would silently
    /// undo one, so both are pinned here rather than left to review.
    #[test]
    fn the_deepgram_api_key_never_escapes() {
        const SECRET: &str = "sk-super-secret-value";
        let backend = SttBackend::Deepgram {
            api_key: Zeroizing::new(SECRET.to_owned()),
            base_url: Some("https://api.eu.deepgram.com".to_owned()),
            diarize: false,
        };

        let debugged = format!("{backend:?}");
        assert!(
            !debugged.contains(SECRET),
            "the API key reached a Debug rendering: {debugged}",
        );
        assert!(
            !debugged.contains("api.eu.deepgram.com"),
            "nor did the base URL, which can carry a credential of its own: \
             {debugged}",
        );
        assert!(debugged.contains("***"), "expected a redaction: {debugged}");

        let json = serde_json::to_string(&backend).expect("the config serializes");
        assert!(
            !json.contains(SECRET),
            "the API key reached a serialized config: {json}",
        );
        assert!(
            !json.contains("api.eu.deepgram.com"),
            "the base URL is not serialized either: a URL can carry its own \
             credential, so it is read from config and never written back: {json}",
        );
    }
}

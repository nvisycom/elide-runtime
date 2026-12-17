//! [`Fallback`]: what a policy does to whatever its rules leave, in every
//! modality.

use elide::primitive::Color;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{AudioRedaction, ImageRedaction, ModalityRedactions, TabularRedaction, TextRedaction};

/// A policy's catch-all: one operator for each modality, every one required.
///
/// A rule may name an operator for some modalities only. A fallback names one
/// for each, so every entity a policy scopes is redacted in whatever modality it
/// turns up, unless a rule explicitly keeps it.
///
/// Start from the [default], which removes, and replace what should differ:
///
/// ```
/// # use elide_runtime_governance::redaction::{Fallback, TextRedaction};
/// let fallback = Fallback::default().with_text_and_cells(TextRedaction::Pseudonymize);
/// ```
///
/// [default]: Self::default
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "A policy's catch-all: one operator for each modality, every one required, \
    applied to an entity the policy scopes that no rule claimed."
)]
pub struct Fallback {
    /// Operator for text-modality entities.
    pub text: TextRedaction,
    /// Operator for tabular-modality entities.
    pub tabular: TabularRedaction,
    /// Operator for image-modality entities.
    pub image: ImageRedaction,
    /// Operator for audio-modality entities.
    pub audio: AudioRedaction,
}

impl Default for Fallback {
    /// A fallback that leaves nothing of an entity in any modality: text and
    /// cells removed, an image region covered in black, an audio interval
    /// silenced.
    ///
    /// An image cannot lose its pixels, so covering is how a region goes;
    /// blurring and pixelating can be partly reversed. Audio is silenced in
    /// place rather than cut out, so the clip keeps its length and every later
    /// interval its timing.
    fn default() -> Self {
        Self {
            text: TextRedaction::Remove,
            tabular: TabularRedaction::Cell {
                spec: TextRedaction::Remove,
            },
            image: ImageRedaction::Cover {
                color: Color::BLACK,
            },
            audio: AudioRedaction::Cover,
        }
    }
}

impl Fallback {
    /// A fallback that leaves every entity as it is, in every modality: a
    /// policy that detects what it scopes and redacts only what its rules do.
    #[must_use]
    pub fn keep() -> Self {
        Self {
            text: TextRedaction::Keep,
            tabular: TabularRedaction::Cell {
                spec: TextRedaction::Keep,
            },
            image: ImageRedaction::Keep,
            audio: AudioRedaction::Keep,
        }
    }

    /// The same fallback, running `spec` on text and on tabular cells, which
    /// elide backs with text; image and audio stay as they were.
    #[must_use]
    pub fn with_text_and_cells(self, spec: TextRedaction) -> Self {
        Self {
            text: spec.clone(),
            tabular: TabularRedaction::Cell { spec },
            ..self
        }
    }
}

impl From<&Fallback> for ModalityRedactions {
    /// The same operators, each set.
    fn from(fallback: &Fallback) -> Self {
        Self {
            text: Some(fallback.text.clone()),
            tabular: Some(fallback.tabular.clone()),
            image: Some(fallback.image.clone()),
            audio: Some(fallback.audio.clone()),
        }
    }
}

//! Per-modality redaction operator specs, and the map a rule carries.
//!
//! The closed wire vocabulary a policy author picks from in a rule's `action`,
//! plus the [`ModalityRedactions`] map that wires one operator per modality.
//!
//! Each modality has its own enum because the operator catalog differs by
//! modality. Text carries the full elide built-in set ([`Remove`], [`Keep`],
//! [`Mask`], [`Replace`], [`Hash`], `Fake`, [`Pseudonymize`], `Encrypt`,
//! `HmacHash`, [`Truncate`], [`Clamp`], [`GeneralizeDate`], and the
//! [`WithFallback`] wrapper). Image, audio, and tabular each carry their own
//! operator sets (blur/pixelate/blackbox for image, silence/beep for audio,
//! drop-row/drop-column plus cell-level text ops for tabular).
//!
//! The split between these enums (the spec) and elide's [`Operator<M>`] trait
//! is intentional: the spec is the serializable, author-facing wire shape; the
//! engine compiles each variant into the matching runtime operator instance at
//! apply time.
//!
//! [`Remove`]: elide::redaction::operators::Remove
//! [`Keep`]: elide::redaction::operators::Keep
//! [`Mask`]: elide::redaction::operators::Mask
//! [`Replace`]: elide::redaction::operators::Replace
//! [`Hash`]: elide::redaction::operators::Sha2Hash
//! [`Pseudonymize`]: elide::redaction::operators::Pseudonymize
//! [`Truncate`]: elide::redaction::operators::Truncate
//! [`Clamp`]: elide::redaction::operators::Clamp
//! [`GeneralizeDate`]: elide::redaction::operators::GeneralizeDate
//! [`WithFallback`]: elide::redaction::operators::WithFallback
//! [`Operator<M>`]: elide::redaction::Operator

mod audio;
mod image;
mod tabular;
mod text;

use elide::primitive::Color;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use self::audio::AudioRedaction;
pub use self::image::ImageRedaction;
pub use self::tabular::TabularRedaction;
pub use self::text::{ClampBucket, TerminalFallback, TextRedaction};

/// Per-modality operator specs carried by a rule's `action`.
///
/// A single rule can name an operator for every modality the workspace
/// supports. At apply time the redaction phase picks the operator matching the
/// entity's modality (engine reads the right field directly via
/// `redactions.text.as_ref()` etc.). A modality a rule leaves out falls to the
/// remaining rules, this policy's and the later policies', then to each
/// policy's fallback in policy order; an entity nothing covers is left visible.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "One operator per modality, as a rule's `action` or a policy's \
    `fallback` carries them. At apply time the operator matching the entity's modality \
    runs. A modality a rule leaves out falls to the remaining rules, this policy's and the \
    later policies', then to each policy's fallback in policy order; an entity nothing \
    covers is left visible."
)]
pub struct ModalityRedactions {
    /// Operator for text-modality entities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextRedaction>,
    /// Operator for tabular-modality entities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tabular: Option<TabularRedaction>,
    /// Operator for image-modality entities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageRedaction>,
    /// Operator for audio-modality entities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioRedaction>,
}

impl ModalityRedactions {
    /// An action that runs `spec` on text entities and leaves every other
    /// modality untouched.
    ///
    /// A shortcut for the common "text-only" case, as in
    /// `ModalityRedactions::text(TextRedaction::Remove)`. Every regulatory
    /// template constructor uses this shape; expressing it as a builder saves
    /// the `..Default::default()` boilerplate at every call site.
    #[must_use]
    pub fn text(spec: TextRedaction) -> Self {
        Self {
            text: Some(spec),
            ..Self::default()
        }
    }

    /// A text operator applied wherever text lives: text and tabular cells.
    ///
    /// Tabular cells count because elide backs them with text. The shape a
    /// records-oriented policy wants. A rule built with [`text`] alone matches
    /// a tabular entity and attaches nothing, so the cell passes through
    /// unredacted with no error — this closes that gap for the operators
    /// tabular shares.
    ///
    /// Image and audio are deliberately absent: their vocabularies are regions
    /// and spans, so a `GeneralizeDate` or a `Clamp` has no counterpart there.
    /// A policy covering those media names their operators explicitly, or
    /// takes [`remove`], which does.
    ///
    /// [`text`]: Self::text
    /// [`remove`]: Self::remove
    #[must_use]
    pub fn text_and_cells(spec: TextRedaction) -> Self {
        Self {
            text: Some(spec.clone()),
            tabular: Some(TabularRedaction::Cell { spec }),
            ..Self::default()
        }
    }

    /// An action that leaves nothing of an entity in any modality: text and
    /// cells removed, an image region covered in black, an audio interval
    /// silenced.
    ///
    /// An image cannot lose its pixels, so covering is how a region goes;
    /// blurring and pixelating can be partly reversed. Audio is silenced in
    /// place rather than cut out, so the clip keeps its length and every later
    /// interval its timing.
    #[must_use]
    pub fn remove() -> Self {
        Self {
            text: Some(TextRedaction::Remove),
            tabular: Some(TabularRedaction::Cell {
                spec: TextRedaction::Remove,
            }),
            image: Some(ImageRedaction::Cover {
                color: Color::BLACK,
            }),
            audio: Some(AudioRedaction::Cover),
        }
    }

    /// An action that runs `spec` on tabular entities and leaves the rest
    /// untouched.
    ///
    /// The same shortcut as [`Self::text`], for the tabular slot.
    #[must_use]
    pub fn tabular(spec: TabularRedaction) -> Self {
        Self {
            tabular: Some(spec),
            ..Self::default()
        }
    }

    /// An action that runs `spec` on image entities and leaves the rest
    /// untouched.
    ///
    /// The same shortcut as [`Self::text`], for the image slot.
    #[must_use]
    pub fn image(spec: ImageRedaction) -> Self {
        Self {
            image: Some(spec),
            ..Self::default()
        }
    }

    /// An action that runs `spec` on audio entities and leaves the rest
    /// untouched.
    ///
    /// The same shortcut as [`Self::text`], for the audio slot.
    #[must_use]
    pub fn audio(spec: AudioRedaction) -> Self {
        Self {
            audio: Some(spec),
            ..Self::default()
        }
    }

    /// `true` when no operator is set for any modality, so the action does
    /// nothing.
    ///
    /// A rule whose `action` is empty after deserialization is an author error,
    /// and the request validator rejects it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_none()
            && self.tabular.is_none()
            && self.image.is_none()
            && self.audio.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::{ModalityRedactions, TabularRedaction, TextRedaction};

    #[test]
    fn text_and_cells_reaches_cells_as_well_as_text() {
        // A rule built with `text` alone matches a tabular entity
        // and attaches nothing, so the cell survives unredacted
        // with no error. `text_and_cells` is what closes that.
        let action = ModalityRedactions::text_and_cells(TextRedaction::Remove);

        assert_eq!(action.text, Some(TextRedaction::Remove));
        assert_eq!(
            action.tabular,
            Some(TabularRedaction::Cell {
                spec: TextRedaction::Remove,
            }),
            "the same operator, applied to the cell's own text",
        );
    }

    #[test]
    fn text_and_cells_leaves_image_and_audio_alone() {
        // Deliberate: their vocabularies are regions and spans, so
        // an operator like `GeneralizeDate` has no counterpart. A
        // policy covering those media names their operators itself
        // rather than inheriting a substitute that would change
        // what the policy promises.
        let action = ModalityRedactions::text_and_cells(TextRedaction::Pseudonymize);

        assert!(action.image.is_none());
        assert!(action.audio.is_none());
    }
}

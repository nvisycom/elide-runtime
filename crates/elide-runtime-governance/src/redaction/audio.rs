//! [`AudioRedaction`]: the operator spec an audio-modality policy
//! rule carries.
//!
//! Each variant mirrors an elide built-in operator the engine
//! constructs at apply time:
//!
//! - [`AudioRedaction::Remove`] → `elide::redaction::operators::Remove`
//!   cuts the interval out, shortening the clip.
//! - [`AudioRedaction::Keep`] → `elide::redaction::operators::Keep`
//!   passes the interval through unchanged.
//! - [`AudioRedaction::Cover`] → `elide::redaction::operators::Cover`
//!   silences the interval in place, preserving the clip's length
//!   and downstream timing.
//! - [`AudioRedaction::Beep`] → `elide::redaction::operators::Beep`
//!   overlays a tone over the interval (the broadcast-bleep
//!   treatment).

use elide::modality::audio::Waveform;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Operator spec a rule's `action` carries for an audio entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AudioRedaction {
    /// Cut the matched interval out, shortening the clip.
    #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
    Remove,
    /// Pass the interval through unchanged.
    #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
    Keep,
    /// Silence the matched interval in place, preserving clip length
    /// and later timing.
    #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
    Cover,
    /// Overlay a tone over the matched interval (the broadcast
    /// "bleep"); preserves duration.
    Beep {
        /// Tone frequency in Hertz, by default 1 kHz, the broadcast
        /// convention.
        #[serde(default = "default_beep_hz")]
        hz: f32,
        /// Peak amplitude in `0.0..=1.0` of full scale, by default 0.5.
        ///
        /// The default is audible but not painful, and never clips.
        #[serde(default = "default_beep_amplitude")]
        amplitude: f32,
        /// Tone shape, by default sine.
        #[serde(default = "default_beep_waveform")]
        waveform: Waveform,
    },
}

fn default_beep_hz() -> f32 {
    1000.0
}

fn default_beep_amplitude() -> f32 {
    0.5
}

fn default_beep_waveform() -> Waveform {
    Waveform::Sine
}

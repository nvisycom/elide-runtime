//! Compile audio-modality rules to elide operators + attach to an
//! [`Anonymizer<Audio>`].

use elide::modality::audio::Audio;
use elide::redaction::Anonymizer;
use elide::{Error, ErrorKind, Result};
use elide_runtime_governance::policy::Policy;
use elide_runtime_governance::redaction::{AudioRedaction, ModalityRedactions};

use super::operator::audio::AudioOp;
use super::target::{Target, attach_policies};

/// Attach every audio-applicable rule from `policies` onto an
/// already-constructed anonymizer.
pub(crate) fn attach_policies_audio(
    anonymizer: Anonymizer<Audio>,
    policies: &[Policy],
) -> Result<Anonymizer<Audio>> {
    attach_policies(anonymizer, policies, compile_one)
}

fn compile_one(
    target: Target<'_, Audio>,
    redactions: &ModalityRedactions,
) -> Result<Anonymizer<Audio>> {
    let Some(spec) = &redactions.audio else {
        return Ok(target.passthrough());
    };
    compile_spec(target, spec)
}

fn compile_spec(target: Target<'_, Audio>, spec: &AudioRedaction) -> Result<Anonymizer<Audio>> {
    // Named here rather than in elide's message, which knows the
    // parameter but not which policy set it.
    let policy_id = target.policy_id();
    let op = AudioOp::try_from(spec).map_err(|err| {
        Error::new(
            ErrorKind::Configuration,
            format!("policy `{policy_id}`: {err}"),
        )
    })?;
    Ok(op.attach_to(target))
}

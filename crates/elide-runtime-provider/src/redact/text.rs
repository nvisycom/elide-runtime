//! Compile text-modality rules to elide operators + attach to an
//! [`Anonymizer<Text>`].

use elide::Result;
use elide::modality::text::Text;
use elide::redaction::Anonymizer;
use elide_runtime_governance::policy::Policy;
use elide_runtime_governance::redaction::{ModalityRedactions, TextRedaction};

use super::operator::text::{TextOperatorContext, compile_and_attach};
use super::target::{Target, attach_policies};

/// Attach every text-applicable rule from `policies` onto an
/// already-constructed anonymizer.
pub(crate) fn attach_policies_text(
    anonymizer: Anonymizer<Text>,
    policies: &[Policy],
    ctx: &TextOperatorContext,
) -> Result<Anonymizer<Text>> {
    attach_policies(anonymizer, policies, |target, redactions| {
        compile_one(target, redactions, ctx)
    })
}

fn compile_one(
    target: Target<'_, Text>,
    redactions: &ModalityRedactions,
    ctx: &TextOperatorContext,
) -> Result<Anonymizer<Text>> {
    match &redactions.text {
        None => Ok(target.passthrough()),
        Some(spec) => compile_spec(target, spec, ctx),
    }
}

fn compile_spec(
    target: Target<'_, Text>,
    spec: &TextRedaction,
    ctx: &TextOperatorContext,
) -> Result<Anonymizer<Text>> {
    compile_and_attach(spec, ctx, target)
}

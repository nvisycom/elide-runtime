//! Compile text-modality rules to elide operators + attach to an
//! [`Anonymizer<Text>`].

use elide::Result;
use elide::modality::text::Text;
use elide::redaction::Anonymizer;
use elide_runtime_governance::redaction::ModalityRedactions;

use super::dispatch::{Target, attach_policies};
use super::operator::text::{TextOperatorContext, compile_and_attach};
use super::selector::Scoped;

/// Attach every text-applicable rule from `policies` onto an
/// already-constructed anonymizer.
pub(crate) fn attach_policies_text(
    anonymizer: Anonymizer<Text>,
    policies: &[Scoped<'_>],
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
        Some(spec) => compile_and_attach(spec, ctx, target),
    }
}

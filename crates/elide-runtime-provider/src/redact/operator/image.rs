//! Image-modality operator builder.
//!
//! Symmetric with [`super::text`]: builds an [`ImageOp`] from an
//! `ImageRedaction` spec, dispatches it onto a [`Target`] with the right
//! concrete elide operator type. Image operators do not cross modalities, so
//! the vocabulary lives on its own.

use elide::modality::image::Image;
use elide::redaction::Anonymizer;
use elide::redaction::operators::{Blur, Cover, Keep, Pixelate};
use elide::{Error, Result};
use elide_runtime_governance::redaction::ImageRedaction;

use crate::redact::dispatch::Target;

/// The operator an `ImageRedaction` names, attached by [`attach_to`].
///
/// An enum rather than text's shared `Arc<dyn DynOperator<M>>`: no image
/// operator seeds another's fallback, so each spec maps to one concrete
/// operator, attached by value with no boxing.
///
/// [`attach_to`]: Self::attach_to
pub(in crate::redact) enum ImageOp {
    Keep,
    Blur(Blur),
    Pixelate(Pixelate),
    Cover(Cover),
}

impl ImageOp {
    /// Attach `self` to `target`.
    pub(in crate::redact) fn attach_to(self, target: Target<'_, Image>) -> Anonymizer<Image> {
        match self {
            ImageOp::Keep => target.attach_with(Keep),
            ImageOp::Blur(op) => target.attach_with(op),
            ImageOp::Pixelate(op) => target.attach_with(op),
            ImageOp::Cover(op) => target.attach_with(op),
        }
    }
}

impl TryFrom<&ImageRedaction> for ImageOp {
    type Error = Error;

    /// Build the operator `spec` names.
    ///
    /// Fails with [`Configuration`] when elide rejects a parameter: a blur
    /// under one pixel or a mosaic block under two would leave the region
    /// readable.
    ///
    /// [`Configuration`]: elide::ErrorKind::Configuration
    fn try_from(spec: &ImageRedaction) -> Result<Self> {
        Ok(match spec {
            ImageRedaction::Keep => Self::Keep,
            ImageRedaction::Blur { sigma } => Self::Blur(Blur::new(*sigma)?),
            ImageRedaction::Pixelate { block_size } => Self::Pixelate(Pixelate::new(*block_size)?),
            ImageRedaction::Cover { color } => Self::Cover(Cover::new(*color)),
        })
    }
}

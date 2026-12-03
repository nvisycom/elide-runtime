#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

//! The primitives every runtime crate shares: what a caller asserts
//! about a document ([`DocumentContext`]), how a file is identified
//! ([`Sha256`]), and one walk
//! over every modality ([`each_modality!`]).
//!
//! Nothing here is governance, deployment, or engine: those have
//! their own crates, each building on this one.

mod context;
mod digest;
mod modality;
mod salt;
pub mod strict;
#[cfg(feature = "testing")]
#[cfg_attr(docsrs, doc(cfg(feature = "testing")))]
pub mod testing;

/// The path [`each_modality!`] names elide's modality markers by, so
/// the macro expands the same in any crate. Not part of the API.
#[doc(hidden)]
pub use elide as __elide;

pub use self::context::DocumentContext;
pub use self::digest::Sha256;
pub use self::salt::Salt;

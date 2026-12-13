//! [`Source`]: the file a pending report was read from.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::file::{Salt, Sha256};

/// The file a pending report's detections were read from.
///
/// Both fields let whoever holds the redacted file test a guess at a withheld
/// value, which is why the certificate carries neither: keep them with the
/// issuer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// The file's digest.
    ///
    /// [Anonymize] refuses any other file: the report's entities sit at offsets
    /// into these bytes, and in others they would land on different content.
    ///
    /// [Anonymize]: crate::Engine::anonymize
    pub sha256: Sha256,
    /// The salt the [certificate] seals the file's digest with, drawn fresh by
    /// each analyze.
    ///
    /// The certificate's recipient could confirm a guessed withheld value
    /// against a plain digest of the original, so it carries the [sealed] one.
    /// Given this and the original, anyone can check it.
    ///
    /// [certificate]: crate::certificate::DocumentCertificate
    /// [sealed]: Salt::seal
    pub salt: Salt,
}

impl Source {
    /// The source of `bytes`, with a fresh salt, for the pending report analyze
    /// writes.
    ///
    /// # Errors
    ///
    /// Fails as [`Salt::random`] does.
    pub fn of(bytes: &[u8]) -> elide::Result<Self> {
        Ok(Self {
            sha256: Sha256::of(bytes),
            salt: Salt::random()?,
        })
    }
}

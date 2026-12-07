//! [`KeyConfig`]: which cryptographic key provider to build, as
//! data.
//!
//! Every other part of a request's configuration is already
//! serializable, because it *describes* something the engine
//! compiles later. A [`KeyProvider`] is not: it is behavior, a
//! trait object answering "the key for entities carrying this
//! label". So this names a provider and builds one, rather than
//! deserializing it.
//!
//! Supplied per call, not per deployment. A key belongs to the
//! caller asking for redaction, not to the process serving them: a
//! host holding one tenant's key on the provider would have to
//! rebuild the provider per tenant, and could not run two tenants
//! through the same one. So a [`KeyConfig`] travels with the
//! anonymize call that needs it, and a call whose policies name no
//! keyed operator carries none.
//!
//! Elide ships one [`KeyProvider`], so this has one variant. It is
//! `#[non_exhaustive]` so that per-label keys, a keyset with
//! rotation, or a network-backed store can each become a variant
//! without breaking a caller.
//!
//! [`KeyProvider`]: elide::redaction::operators::KeyProvider

use std::sync::Arc;

use elide::redaction::operators::{KeyProvider, StaticKey};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Which key provider the [`hmac_hash`] and [`encrypt`] operators
/// resolve through for one anonymize call.
///
/// One provider backs both. A policy naming either operator
/// without one supplied fails when the call compiles, naming the
/// policy and the operator, rather than redacting with some
/// default key.
///
/// # Secrets
///
/// [`Static`] carries the key itself, so a serialized `KeyConfig`
/// *is* key material and must be handled as such: it belongs in a
/// request body over an encrypted channel, never in a log, a trace,
/// or anything persisted in the clear. [`Debug`] prints no key
/// bytes, but that is a courtesy, not a boundary.
///
/// [`hmac_hash`]: elide_runtime_governance::redaction::TextRedaction::HmacHash
/// [`encrypt`]: elide_runtime_governance::redaction::TextRedaction::Encrypt
/// [`Static`]: Self::Static
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "Which key provider the `hmac_hash` and `encrypt` operators resolve \
    through for one anonymize call. One provider backs both. A policy naming either operator \
    without one supplied fails when the call compiles, naming the policy and the operator, \
    rather than redacting with some default key.\n\n\
    A `static` config carries the key itself, so it is key material: send it over an \
    encrypted channel, and never log or persist it in the clear."
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum KeyConfig {
    /// One key for every label, for the length of one call.
    ///
    /// The common case, and elide's own [`StaticKey`]. Per-label
    /// keys would be a variant of their own.
    #[schemars(description = "One key for every label, for the length of one call.")]
    Static {
        /// The key: exactly 32 bytes for AES-256, any length for HMAC.
        ///
        /// Wiped when the config drops, as elide's [`StaticKey`]
        /// wipes its own copy.
        #[schemars(with = "Vec<u8>")]
        #[schemars(description = "The key: exactly 32 bytes for AES-256, any length for HMAC.")]
        key: Zeroizing<Vec<u8>>,
    },
}

impl KeyConfig {
    /// Build the key provider this config names, which `HmacHash` and
    /// `Encrypt` resolve through.
    #[must_use]
    pub fn build(&self) -> Arc<dyn KeyProvider> {
        match self {
            Self::Static { key } => Arc::new(StaticKey::new(key.to_vec())),
        }
    }
}

/// Never prints key material.
impl std::fmt::Debug for KeyConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Static { .. } => f.debug_struct("Static").finish_non_exhaustive(),
        }
    }
}

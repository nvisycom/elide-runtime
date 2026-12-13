//! [`Salt`]: the random bytes a certificate's source digest is sealed with.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use elide::{Error, ErrorKind};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::Digest;

use crate::Sha256;
use crate::digest::hex32;

/// 32 random bytes that seal a digest of a file, written as 64 lowercase hex
/// digits.
///
/// A certificate travels with a redacted file, and its recipient knows all of
/// the original but the values withheld. A plain digest of the original would
/// let them fill in a guess for a low-entropy value (a date of birth, an
/// account number), hash the result, and confirm it. A [sealed] digest cannot
/// be recomputed without the salt, which stays with the issuer: whoever is
/// given both the original and the salt can check it, decoding the salt's hex
/// to its 32 bytes first:
/// `{ printf %s "$SALT" | xxd -r -p; cat original; } | sha256sum`.
///
/// Each document gets its own, so one leaked salt unseals one certificate, and
/// two certificates of the same original do not show it. Its [`Debug`] form
/// does not print it.
///
/// [sealed]: Self::seal
/// [`Debug`]: fmt::Debug
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Salt([u8; 32]);

impl Salt {
    /// A fresh salt from the operating system's random source.
    ///
    /// # Errors
    ///
    /// Returns [`Processing`] when the operating system has no randomness to
    /// give.
    ///
    /// [`Processing`]: ErrorKind::Processing
    pub fn random() -> Result<Self, Error> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|err| {
            Error::new(
                ErrorKind::Processing,
                format!("the operating system gave no random bytes for a salt: {err}"),
            )
        })?;
        Ok(Self(bytes))
    }

    /// The SHA-256 of the salt followed by `bytes`.
    #[must_use]
    pub fn seal(&self, bytes: &[u8]) -> Sha256 {
        let digest = sha2::Sha256::new()
            .chain_update(self.0)
            .chain_update(bytes)
            .finalize();
        Sha256::from_bytes(digest.into())
    }

    /// The raw 32 bytes of the salt, for a caller that needs them, not hex.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for Salt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Salt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Salt(..)")
    }
}

impl FromStr for Salt {
    type Err = Error;

    /// Read 64 lowercase hex digits, as [`Display`] writes them.
    ///
    /// # Errors
    ///
    /// Returns [`MalformedInput`] for anything else, without repeating the
    /// input.
    ///
    /// [`Display`]: fmt::Display
    /// [`MalformedInput`]: ErrorKind::MalformedInput
    fn from_str(hex: &str) -> Result<Self, Self::Err> {
        hex32(hex).map(Self).ok_or_else(|| {
            Error::new(
                ErrorKind::MalformedInput,
                "not a salt: expected 64 lowercase hex digits",
            )
        })
    }
}

impl Serialize for Salt {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Salt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let hex = Cow::<str>::deserialize(deserializer)?;
        hex.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for Salt {
    fn schema_name() -> Cow<'static, str> {
        "Salt".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "32 random bytes sealing a certificate's source digest, as 64 lowercase hex digits.",
            "type": "string",
            "pattern": "^[0-9a-f]{64}$",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_the_salt_followed_by_the_bytes() {
        let salt = Salt([7; 32]);
        let mut both = vec![7; 32];
        both.extend_from_slice(b"a document");
        assert_eq!(salt.seal(b"a document"), Sha256::of(&both));
        // What the documented `xxd -r -p` recipe prints for this
        // salt and file.
        assert_eq!(
            salt.seal(b"a document").to_string(),
            "d235bc78c5cb55b55023d30f1a4247e7f4bfe95201c6db542880e951af8c543a",
        );
        assert_ne!(salt.seal(b"a document"), Sha256::of(b"a document"));
    }

    #[test]
    fn each_salt_is_its_own() {
        let (a, b) = (Salt::random().unwrap(), Salt::random().unwrap());
        assert_ne!(a, b);
        assert_ne!(a.seal(b"a document"), b.seal(b"a document"));
    }

    #[test]
    fn reads_back_what_it_writes_and_debug_hides_it() {
        let salt = Salt::random().unwrap();
        let json = serde_json::to_string(&salt).unwrap();
        assert_eq!(serde_json::from_str::<Salt>(&json).unwrap(), salt);
        assert_eq!(format!("{salt:?}"), "Salt(..)");
        assert!(salt.to_string().to_uppercase().parse::<Salt>().is_err());
    }
}

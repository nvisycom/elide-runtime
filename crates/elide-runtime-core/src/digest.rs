//! [`Sha256`]: the SHA-256 digest of some bytes.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use elide::{Error, ErrorKind};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::Digest;

/// The SHA-256 digest of some bytes, written as 64 lowercase hex digits.
///
/// What a file is identified by outside the engine: anyone holding the file can
/// check it with `sha256sum`, with no part of this workspace. A pending report
/// records its source file's, and a certificate its output file's and each
/// policy's. A certificate's source file is [sealed] instead.
///
/// [sealed]: crate::Salt::seal
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sha256([u8; 32]);

impl Sha256 {
    /// The SHA-256 digest of `bytes`, the same one `sha256sum` reports.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(sha2::Sha256::digest(bytes).into())
    }

    /// The digest whose raw bytes are `bytes`.
    pub(crate) const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The raw 32 digest bytes, for a caller that needs them, not hex.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sha256({self})")
    }
}

impl FromStr for Sha256 {
    type Err = Error;

    /// Read 64 lowercase hex digits, as [`Display`] writes them.
    ///
    /// # Errors
    ///
    /// Returns [`MalformedInput`] for anything else, uppercase digits included:
    /// one digest has one spelling, so two can be compared as strings.
    ///
    /// [`Display`]: fmt::Display
    /// [`MalformedInput`]: ErrorKind::MalformedInput
    fn from_str(hex: &str) -> Result<Self, Self::Err> {
        let malformed = || {
            Error::new(
                ErrorKind::MalformedInput,
                format!("`{hex}` is not a SHA-256 digest: expected 64 lowercase hex digits"),
            )
        };
        hex32(hex).map(Self).ok_or_else(malformed)
    }
}

/// 32 bytes read from 64 lowercase hex digits, or `None` for any other
/// spelling.
pub(crate) fn hex32(hex: &str) -> Option<[u8; 32]> {
    let digits = hex.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let mut bytes = [0u8; 32];
    let (pairs, _) = digits.as_chunks::<2>();
    for (byte, &[high, low]) in bytes.iter_mut().zip(pairs) {
        *byte = (nibble(high)? << 4) | nibble(low)?;
    }
    Some(bytes)
}

/// The value of one lowercase hex digit.
const fn nibble(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

impl Serialize for Sha256 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Sha256 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let hex = Cow::<str>::deserialize(deserializer)?;
        hex.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for Sha256 {
    fn schema_name() -> Cow<'static, str> {
        "Sha256".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A SHA-256 digest, as 64 lowercase hex digits.",
            "type": "string",
            "pattern": "^[0-9a-f]{64}$",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The FIPS 180-2 test vector, so the digest is SHA-256 and not merely 32
    /// bytes of something.
    #[test]
    fn matches_the_standard_test_vector() {
        assert_eq!(
            Sha256::of(b"abc").to_string(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        );
    }

    #[test]
    fn reads_back_what_it_writes() {
        let digest = Sha256::of(b"a document");
        assert_eq!(digest.to_string().parse::<Sha256>().unwrap(), digest);

        let json = serde_json::to_string(&digest).unwrap();
        assert_eq!(json, format!("\"{digest}\""));
        assert_eq!(serde_json::from_str::<Sha256>(&json).unwrap(), digest);
    }

    #[test]
    fn refuses_any_other_spelling() {
        let digest = Sha256::of(b"abc").to_string();
        for bad in [
            digest.to_uppercase(),
            digest[..62].to_owned(),
            format!("{digest}00"),
            format!("{}zz", &digest[..62]),
        ] {
            assert!(bad.parse::<Sha256>().is_err(), "{bad} must not parse");
        }
    }
}

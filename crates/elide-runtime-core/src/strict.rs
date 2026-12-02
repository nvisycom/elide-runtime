//! Strict deserialization where serde's derive is not.
//!
//! `deny_unknown_fields` on an internally tagged enum reaches its
//! struct variants but not its unit ones: serde reads the tag of
//! `{"kind": "keep", "sigma": 4}` and discards the rest. A stray field
//! on an authored value is usually a misplaced intent, so it is
//! refused like any other unknown field.

use serde::{Deserialize, Deserializer};

/// Deserialize a unit variant of an internally tagged enum, refusing
/// any field besides the tag.
///
/// Attach it to each unit variant:
///
/// ```
/// use serde::Deserialize;
///
/// #[derive(Debug, Deserialize)]
/// #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
/// enum Redaction {
///     #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
///     Keep,
///     Blur { sigma: f32 },
/// }
///
/// assert!(serde_json::from_str::<Redaction>(r#"{"kind": "keep"}"#).is_ok());
/// assert!(serde_json::from_str::<Redaction>(r#"{"kind": "keep", "sigma": 4}"#).is_err());
/// ```
///
/// # Errors
///
/// Returns the deserializer's error naming the first field present.
pub fn unit_variant<'de, D: Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
    /// No fields at all, and no room for any.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct NoFields {}

    NoFields::deserialize(deserializer).map(|NoFields {}| ())
}

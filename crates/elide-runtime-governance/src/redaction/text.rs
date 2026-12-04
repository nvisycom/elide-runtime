//! [`TextRedaction`]: the operator spec a text-modality policy rule
//! carries.
//!
//! Each variant mirrors an elide built-in operator the engine
//! constructs at apply time:
//!
//! - [`TextRedaction::Remove`] → `elide::redaction::operators::Remove`
//! - [`TextRedaction::Keep`] → `elide::redaction::operators::Keep`
//! - [`TextRedaction::Mask`] → `elide::redaction::operators::Mask`
//! - [`TextRedaction::Replace`] → `elide::redaction::operators::Replace`
//! - [`TextRedaction::Hash`] → `elide::redaction::operators::Sha2Hash`
//! - [`TextRedaction::Fake`] → `elide_fake::Fake` (locale-aware
//!   surrogate values; the engine wires a `Replace`-with-default-
//!   template fallback for labels outside the core PII catalogue)
//! - [`TextRedaction::Pseudonymize`] →
//!   `elide::redaction::operators::Pseudonymize` (engine wires a
//!   per-request in-memory [`Vault`] and the default [`RandomToken`]
//!   [`Generator`])
//! - [`TextRedaction::Encrypt`] →
//!   `elide::redaction::operators::AesEncrypt` (engine wires the
//!   per-tenant AES [`KeyProvider`])
//! - [`TextRedaction::HmacHash`] →
//!   `elide::redaction::operators::HmacHash` (engine wires the
//!   per-tenant [`KeyProvider`]; distinct from [`Hash`] because the
//!   HMAC key stays secret, blocking offline dictionary attacks a
//!   public salt does not: the PCI DSS v4.0.1 §3.5.1 "keyed hash"
//!   posture)
//! - [`TextRedaction::Truncate`] →
//!   `elide::redaction::operators::Truncate` (physically drop the
//!   middle of the value; distinct from [`Mask`] which preserves
//!   length: the PCI DSS §3.5.1 truncation posture for stored PAN)
//! - [`TextRedaction::Clamp`] →
//!   `elide::redaction::operators::Clamp` (numeric ceiling/floor →
//!   bucket label; the HIPAA §164.514(b)(2)(i)(C) age-cap posture)
//! - [`TextRedaction::GeneralizeDate`] →
//!   `elide::redaction::operators::GeneralizeDate` (reduce date
//!   granularity; the HIPAA §164.514(b)(2)(i)(C) date-generalization
//!   posture)
//!
//! [`Clamp`] and [`GeneralizeDate`] each carry an optional
//! `fallback` field that runs when the entity value isn't the
//! operator's shape (a non-numeric age, a free-text date). The
//! fallback is one of the four terminal operators: [`Remove`],
//! [`Keep`], [`Replace`], [`Mask`]: so the engine builds a
//! concrete `elide::WithFallback<primary, fallback>` without
//! type erasure. `None` removes (elide's baked-in default).
//!
//! No `Custom` escape hatch: every operator the wire format admits
//! is predefined. New built-ins land in elide first, then surface
//! here as new variants.
//!
//! [`Clamp`]: TextRedaction::Clamp
//! [`Remove`]: TextRedaction::Remove
//! [`GeneralizeDate`]: TextRedaction::GeneralizeDate
//! [`Hash`]: TextRedaction::Hash
//! [`Keep`]: TextRedaction::Keep
//! [`Mask`]: TextRedaction::Mask
//! [`Replace`]: TextRedaction::Replace
//! [`Generator`]: https://docs.rs/elide/latest/elide/redaction/generator/trait.Generator.html
//! [`KeyProvider`]: https://docs.rs/elide/latest/elide/redaction/operators/trait.KeyProvider.html
//! [`RandomToken`]: https://docs.rs/elide/latest/elide/redaction/generator/struct.RandomToken.html
//! [`Vault`]: https://docs.rs/elide/latest/elide/redaction/vault/trait.Vault.html

use std::collections::HashMap;

use elide::primitive::LanguageTag;
use elide::redaction::operators::{DateGranularity, DateStyle, Sha2Algorithm};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Text a [`TextRedaction::Clamp`] emits for out-of-range values.
///
/// Three forms, deserialized untagged so callers can pick the
/// terser one for the case at hand:
///
/// - **Plain string** (`"90 or older"`): English-only shorthand.
/// - **Localized map** (`{"en": "90 or older", "fr": "90 ou plus"}`):
///   one entry per language the deployment ships; missing locales
///   fall back to English at render time.
/// - **Format template** (`{"format": "{n} or older"}`): the
///   engine substitutes `{n}` for the threshold, so a ceiling of
///   `90` renders `"90 or older"` without the caller repeating the
///   number. Same rendering in every language.
///
/// Round-trips through serde as whichever form the caller wrote.
///
/// Read strictly: an object holding `format` is a format template
/// and holds nothing else, so `{"format": "{n}+", "french": "…"}` is
/// refused rather than read as a template that drops `french`, or as
/// a two-language map keyed `format` and `french`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum ClampBucket {
    /// Plain English-only string.
    Plain(String),
    /// Format template whose `{n}` the engine replaces with the
    /// threshold.
    ///
    /// The rendering is the same in every language.
    Format {
        /// The template string. `{n}` is substituted; other text
        /// is literal.
        format: String,
    },
    /// Localized map, keyed by BCP-47 language tag.
    Localized(HashMap<LanguageTag, String>),
}

impl<'de> Deserialize<'de> for ClampBucket {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;

        /// The two shapes on the wire, before the object is told apart.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Plain(String),
            Object(HashMap<String, String>),
        }

        match Wire::deserialize(deserializer)? {
            Wire::Plain(text) => Ok(Self::Plain(text)),
            Wire::Object(mut object) => match object.remove("format") {
                Some(format) if object.is_empty() => Ok(Self::Format { format }),
                Some(_) => {
                    let mut others: Vec<_> = object.into_keys().collect();
                    others.sort_unstable();
                    Err(D::Error::custom(format!(
                        "a formatted clamp bucket holds only `format`, not also `{}`",
                        others.join("`, `"),
                    )))
                }
                None => object
                    .into_iter()
                    .map(|(tag, text)| Ok((tag.parse().map_err(D::Error::custom)?, text)))
                    .collect::<Result<_, D::Error>>()
                    .map(Self::Localized),
            },
        }
    }
}

/// Fallback operator for a value a declinable primary operator doesn't
/// apply to.
///
/// The declinable primaries are [`TextRedaction::Clamp`] and
/// [`TextRedaction::GeneralizeDate`].
///
/// The four operators that always apply and produce a deterministic
/// output without needing engine-side infrastructure (no key
/// provider, no vault). Enough to satisfy every regulatory
/// pattern the shipped templates need: `Clamp/GeneralizeDate → Remove` (the safe
/// default), `→ Replace { template }` (an explicit placeholder),
/// or `→ Mask` / `→ Keep` on the rare occasion those fit.
///
/// Absent from the primary's spec, elide's baked-in default is
/// [`Remove`]: a bare [`TextRedaction::Clamp`] without a `fallback`
/// removes values that aren't numeric.
///
/// [`Remove`]: TerminalFallback::Remove
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TerminalFallback {
    /// See [`TextRedaction::Remove`].
    #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
    Remove,
    /// See [`TextRedaction::Keep`].
    #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
    Keep,
    /// See [`TextRedaction::Replace`].
    Replace {
        /// Template string, by default `[{label}]`.
        #[serde(default = "default_replace_template")]
        template: String,
    },
    /// See [`TextRedaction::Mask`].
    Mask {
        /// The character that replaces masked positions.
        #[serde(default = "default_mask_char")]
        mask_char: char,
        /// Characters to leave unmasked at the start of the value.
        #[serde(default, skip_serializing_if = "is_zero")]
        keep_prefix: usize,
        /// Characters to leave unmasked at the end of the value.
        #[serde(default, skip_serializing_if = "is_zero")]
        keep_suffix: usize,
    },
}

/// Operator spec a `redact` text rule carries.
#[derive(Debug, Clone, PartialEq)]
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TextRedaction {
    /// Delete the matched span entirely.
    #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
    Remove,
    /// Pass the value through unchanged.
    #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
    Keep,
    /// Character-replacement masking, keeping some leading and trailing
    /// characters.
    ///
    /// Leaves `keep_prefix` leading and `keep_suffix` trailing
    /// characters visible; masks the rest with `mask_char`.
    Mask {
        /// The character that replaces masked positions.
        #[serde(default = "default_mask_char")]
        mask_char: char,
        /// Characters to leave unmasked at the start of the value.
        /// `0` (the default) masks from the start.
        #[serde(default, skip_serializing_if = "is_zero")]
        keep_prefix: usize,
        /// Characters to leave unmasked at the end of the value.
        /// `0` (the default) masks through to the end.
        #[serde(default, skip_serializing_if = "is_zero")]
        keep_suffix: usize,
    },
    /// Substitute the span with a fixed template that may use `{label}`
    /// / `{value}` / `{coref}`.
    Replace {
        /// Template string, by default `[{label}]`.
        #[serde(default = "default_replace_template")]
        template: String,
    },
    /// One-way SHA-2 hash with optional salt.
    Hash {
        /// SHA-256 (default) or SHA-512.
        #[serde(default)]
        algorithm: Sha2Algorithm,
        /// Salt prepended to the value before hashing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        salt: Option<String>,
    },
    /// Swap the matched span for a locale-aware fake value, consistent
    /// across a run.
    ///
    /// Picks the locale from the entity's BCP-47 `language` tag,
    /// falling back to `default_language` (English unless overridden)
    /// when the entity carries none. Coreferent mentions of the same
    /// real-world entity collapse to the same surrogate within a run.
    /// Labels outside the built-in PII catalogue fall through to
    /// [`Replace`] with `fallback_template`.
    ///
    /// [`Replace`]: TextRedaction::Replace
    Fake {
        /// BCP-47 tag for an entity carrying no language of its own, by
        /// default English (`"en"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default_language: Option<LanguageTag>,
        /// Seed mixed into per-entity RNG state, which makes surrogates
        /// reproducible.
        ///
        /// Two runs with the same seed and the same input entities
        /// produce the same surrogates. Defaults to `0`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seed: Option<u64>,
        /// Template for entity labels outside the built-in PII
        /// catalogue, which `Fake` can't generate.
        ///
        /// Supports the same `{label}` / `{value}` / `{coref}`
        /// placeholders as [`Replace`]. Defaults to `[{label}]`.
        ///
        /// [`Replace`]: TextRedaction::Replace
        #[serde(default = "default_replace_template")]
        fallback_template: String,
    },
    /// Vault-backed pseudonym: every mention of the same entity reads
    /// the same surrogate.
    ///
    /// The engine wires a per-request vault and the default
    /// [`RandomToken`] generator.
    ///
    /// [`RandomToken`]: https://docs.rs/elide/latest/elide/redaction/generator/struct.RandomToken.html
    #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
    Pseudonymize,
    /// Reversible AES-256-GCM ciphertext, under a key supplied with
    /// each anonymize call.
    ///
    /// Raw key material therefore never lives in a serialised policy,
    /// and without a key the policy fails to compile.
    #[serde(deserialize_with = "elide_runtime_core::strict::unit_variant")]
    Encrypt,
    /// Keyed HMAC-SHA-2 digest, under a key supplied with the anonymize
    /// call.
    ///
    /// The key stays secret, so an attacker who obtains the redacted
    /// output cannot enumerate a small input space without the key: the
    /// PCI DSS v4.0.1 §3.5.1 "keyed hash" posture. Distinct from
    /// [`Hash`], whose salt is public. Without a key the policy fails
    /// to compile.
    ///
    /// [`Hash`]: TextRedaction::Hash
    HmacHash {
        /// HMAC-SHA-256 (default) or HMAC-SHA-512.
        #[serde(default)]
        algorithm: Sha2Algorithm,
    },
    /// Physically remove the middle of the value, keeping its leading
    /// and/or trailing run.
    ///
    /// Unlike [`Mask`] this *shortens* the string: the dropped
    /// characters leave no placeholder. The PCI DSS §3.5.1 truncation
    /// posture for stored PAN:
    /// `Truncate { keep_prefix: 6, keep_suffix: 4 }` on
    /// `"4111111111111234"` yields `"4111111234"` (10 chars), where the
    /// analogous [`Mask`] would yield `"411111******1234"` (16 chars,
    /// length preserved).
    ///
    /// A configuration whose kept regions cover (or overlap) the
    /// whole value is rejected at apply time; the operator errors
    /// rather than silently pass through.
    ///
    /// [`Mask`]: TextRedaction::Mask
    Truncate {
        /// Characters to keep at the start of the value.
        #[serde(default, skip_serializing_if = "is_zero")]
        keep_prefix: usize,
        /// Characters to keep at the end of the value.
        #[serde(default, skip_serializing_if = "is_zero")]
        keep_suffix: usize,
    },
    /// Collapse a numeric value beyond a ceiling or floor into a bucket
    /// label.
    ///
    /// A value at or above `ceiling` (or at or below `floor`)
    /// collapses; values in the middle pass through unchanged. The
    /// HIPAA §164.514(b)(2)(i)(C) age posture: everyone ≥90 aggregates
    /// into `"90 or older"`, while a 73-year-old stays `"73"`.
    ///
    /// Values that don't parse as finite numbers are *declined*.
    /// `fallback` names what runs on a declined value; when
    /// absent, elide's baked-in default is [`Remove`] (the safe
    /// posture: a non-numeric age never survives redaction).
    ///
    /// [`Remove`]: TextRedaction::Remove
    Clamp {
        /// Threshold at or above which values collapse to
        /// `ceiling_bucket`; `None` disables it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ceiling: Option<f64>,
        /// Bucket label for values at or above `ceiling`: required when
        /// it is set, else ignored.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ceiling_bucket: Option<ClampBucket>,
        /// Threshold at or below which values collapse to
        /// `floor_bucket`; `None` disables it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        floor: Option<f64>,
        /// Bucket label for values at or below `floor`: required when
        /// it is set, else ignored.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        floor_bucket: Option<ClampBucket>,
        /// Operator for a value that isn't a finite number; `None`
        /// removes it, elide's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fallback: Option<TerminalFallback>,
    },
    /// Reduce a date or timestamp to a coarser granularity, such as its
    /// year.
    ///
    /// The HIPAA §164.514(b)(2)(i)(C) date-generalization posture:
    /// dates directly related to an individual reduced to the year,
    /// preserving cohort-level analytics.
    ///
    /// Values that don't parse as dates are *declined*. `fallback`
    /// names what runs on a declined value; when absent, elide's
    /// baked-in default is [`Remove`].
    ///
    /// [`Remove`]: TextRedaction::Remove
    GeneralizeDate {
        /// Coarseness of the output, by default `Year`.
        #[serde(default)]
        granularity: DateGranularity,
        /// Which input convention to accept, by default `Iso`.
        #[serde(default)]
        style: DateStyle,
        /// Operator for a value that isn't a parseable date; `None`
        /// removes it, elide's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fallback: Option<TerminalFallback>,
    },
}

fn default_replace_template() -> String {
    "[{label}]".to_string()
}

fn default_mask_char() -> char {
    '*'
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::ClampBucket;

    fn read(value: serde_json::Value) -> Result<ClampBucket, String> {
        serde_json::from_value(value).map_err(|err| err.to_string())
    }

    #[test]
    fn each_form_reads_and_round_trips() {
        for value in [
            json!("90 or older"),
            json!({ "format": "{n} or older" }),
            json!({ "en": "90 or older", "fr": "90 ou plus" }),
        ] {
            let bucket = read(value.clone()).expect("reads");
            assert_eq!(serde_json::to_value(&bucket).expect("writes"), value);
        }
        assert!(matches!(
            read(json!({ "format": "{n}+" })),
            Ok(ClampBucket::Format { .. })
        ));
    }

    /// A formatted bucket holds `format` alone: an extra key is
    /// refused rather than dropped, or misread as a language map.
    #[test]
    fn a_formatted_bucket_refuses_another_key() {
        let err = read(json!({ "format": "{n}+", "french": "90 ou plus" })).expect_err("refused");
        assert!(err.contains("french"), "{err}");
    }

    #[test]
    fn a_localized_bucket_refuses_a_malformed_tag() {
        read(json!({ "en": "90 or older", "not a tag": "x" })).expect_err("refused");
    }
}

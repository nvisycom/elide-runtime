//! [`DocumentCertificate`] and the records it names: the document and the
//! policies.

use std::collections::BTreeMap;

use elide::entity::LabelRef;
use elide_runtime_core::{DocumentContext, Sha256};
use elide_runtime_governance::policy::{Policy, TemplateOrigin};
use hipstr::HipStr;
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// What one anonymize withheld from a document, and what it ran over.
///
/// It records the files anonymize read and wrote, and the policies it ran
/// under.
///
/// Issued by the engine's anonymize, to be handed to whoever receives the
/// redacted file: a court, a records requester, a regulator. Nothing it is
/// built from holds a value withheld but the reasons reviewers gave: free text,
/// carried as written, so read them before handing it over.
///
/// Each part can be checked against what it describes: the [document]'s digests
/// against the files, each [policy]'s digest against the policy, and the
/// [redaction]'s report digest against the stored [applied report].
///
/// [document]: Self::document
/// [policy]: Self::policies
/// [redaction]: Self::redaction
/// [applied report]: elide::report::AppliedReport
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DocumentCertificate {
    /// The file anonymize read, and the file it wrote.
    pub document: DocumentRecord,
    /// Every policy anonymize ran under, in the order it was given them.
    pub policies: Vec<PolicyRecord>,
    /// What the caller asserted about the document when it was analyzed.
    ///
    /// It holds the document's languages and jurisdictions, and the request's
    /// purpose, audience, and tags.
    pub context: DocumentContext,
    /// Who ran the redaction, as the caller named them when they asked.
    ///
    /// It is an account id, which the PDF's letterhead can print as a display
    /// name.
    pub redacted_by: String,
    /// When the certificate was issued: when anonymize finished.
    #[schemars(with = "String")]
    pub issued_at: Timestamp,
    /// What was withheld and left visible, and why: elide's certificate.
    ///
    /// It names the applied report it was read from by id and digest.
    pub redaction: elide::certificate::Certificate,
}

impl DocumentCertificate {
    /// How many findings the redacted file withholds, by label.
    ///
    /// The counts the PDF's withheld table shows.
    #[must_use]
    pub fn withheld_by_label(&self) -> BTreeMap<&LabelRef, usize> {
        by_label(
            self.redaction
                .withheld
                .iter()
                .map(|item| &item.finding.label),
        )
    }

    /// How many findings the redacted file leaves visible, by label.
    ///
    /// Counted whatever the reason: those no rule matched, those a reviewer
    /// suppressed, and those a policy kept.
    ///
    /// Per label, the sum of the rows the PDF's visible table shows for it.
    #[must_use]
    pub fn disclosed_by_label(&self) -> BTreeMap<&LabelRef, usize> {
        by_label(
            self.redaction
                .disclosed
                .iter()
                .map(|item| &item.finding.label),
        )
    }
}

/// How many times each label occurs in `labels`.
fn by_label<'a>(labels: impl Iterator<Item = &'a LabelRef>) -> BTreeMap<&'a LabelRef, usize> {
    let mut counts = BTreeMap::new();
    for label in labels {
        *counts.entry(label).or_default() += 1;
    }
    counts
}

/// The file a certificate vouches for: the one anonymize read, and the one it
/// wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DocumentRecord {
    /// The name the caller gave the file anonymize read.
    #[schemars(with = "String")]
    pub name: HipStr<'static>,
    /// The MIME type the caller gave, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub content_type: Option<HipStr<'static>>,
    /// The digest of the file anonymize read, sealed with a salt.
    ///
    /// The issuer keeps the salt; the digest is SHA-256 of the salt's 32 bytes
    /// followed by the file.
    ///
    /// Not the plain digest: the recipient knows all of the file but the values
    /// withheld, and could confirm a guess at one against it. Whoever the
    /// issuer gives the salt (64 hex digits) and the file can check it with
    /// `{ printf %s "$SALT" | xxd -r -p; cat file; } | sha256sum`.
    pub sealed: Sha256,
    /// The digest of the redacted file anonymize wrote.
    pub output: Sha256,
}

/// One policy a certificate was issued under.
///
/// A policy's id is chosen by its author and kept across edits, so on its own
/// it does not say which version ran. The [digest] does.
///
/// [digest]: Self::digest
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PolicyRecord {
    /// The policy's id.
    pub id: Uuid,
    /// The policy's name.
    #[schemars(with = "String")]
    pub name: HipStr<'static>,
    /// The shipped template it was built from, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<TemplateOrigin>,
    /// The digest of the policy as it ran, which says which version ran.
    ///
    /// It is SHA-256 over the policy's JSON form, with every object's keys
    /// sorted, so the same policy always digests the same.
    pub digest: Sha256,
}

impl PolicyRecord {
    /// The record of `policy` as it is now, to name it on a certificate.
    ///
    /// # Panics
    ///
    /// Never in practice: a policy is plain data whose maps are keyed by
    /// strings, so it always serializes to JSON.
    #[must_use]
    pub fn of(policy: &Policy) -> Self {
        let value = serde_json::to_value(policy).expect("a policy always serializes to JSON");
        Self {
            id: policy.id,
            name: policy.name.clone(),
            template: policy.template.clone(),
            digest: Sha256::of(canonical(value).to_string().as_bytes()),
        }
    }
}

/// `value` with every object's keys in sorted order.
///
/// A policy can hold maps whose serialization order varies from run to run, and
/// `serde_json` keeps insertion order when a dependency turns that on.
/// Rebuilding each object from sorted entries gives one spelling either way.
fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.into_iter().collect();
            entries.sort_by(|(a, _), (b, _)| a.cmp(b));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key, canonical(value)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// Two maps with the same entries iterate in different orders (each draws
    /// its own hash seed), so this fails if the digest reads serialization
    /// order.
    #[test]
    fn the_canonical_form_ignores_map_order() {
        let map = || -> HashMap<String, u32> { (0..64).map(|n| (n.to_string(), n)).collect() };
        let spell =
            |map: HashMap<String, u32>| canonical(serde_json::to_value(map).unwrap()).to_string();
        assert_eq!(spell(map()), spell(map()));
    }

    #[test]
    fn the_canonical_form_sorts_nested_objects() {
        let value = serde_json::json!({"b": [{"d": 1, "c": 2}], "a": 0});
        assert_eq!(
            canonical(value).to_string(),
            r#"{"a":0,"b":[{"c":2,"d":1}]}"#,
        );
    }
}

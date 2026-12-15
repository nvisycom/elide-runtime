//! [`Certificate`] and the records it names: the document, the applied report,
//! and the policies.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;

use elide::PartId;
use elide::audit::{AuditDigest, AuditKind, Visibility};
use elide::content::ContentClass;
use elide::entity::{Entity, LabelCatalog, LabelRef};
use elide::modality::{Modality, ModalityLocation};
use elide::primitive::LanguageTag;
use elide::report::{AppliedReport, Parts};
use elide_runtime_core::{DocumentContext, Sha256};
use elide_runtime_governance::builtin_catalog;
use elide_runtime_governance::policy::{Policy, TemplateOrigin};
use hipstr::HipStr;
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::decision::{Decision, decisions};
use crate::finding::{Disclosed, Disclosure, Finding, Withheld};
use crate::stripped::Stripped;

/// What one anonymize withheld from a document, what it left visible, and why.
///
/// It records the files anonymize read and wrote, the applied report it was
/// read from, and the policies it ran under.
///
/// Issued by the engine's anonymize, to be handed to whoever receives the
/// redacted file: a court, a records requester, a regulator. It holds none of
/// the values withheld, and no plain digest of the original they could be
/// confirmed against. Nothing in it quotes the document but the reasons
/// reviewers gave: free text, carried as written, so read them before handing
/// it over.
///
/// Each part can be checked against what it describes: the [document]'s digests
/// against the files, the [report]'s digest against the stored applied report,
/// and each [policy]'s digest against the policy.
///
/// [document]: Self::document
/// [report]: Self::report
/// [policy]: Self::policies
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Certificate {
    /// The file anonymize read, and the file it wrote.
    pub document: DocumentRecord,
    /// The applied report the certificate was read from.
    pub report: ReportRecord,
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
    /// When its last finding was redacted, or `None` when none was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub redacted_at: Option<Timestamp>,
    /// Each finding the output hides, with the operator that hid it.
    ///
    /// Ordered by part, then by where it sits in the part.
    pub withheld: Vec<Withheld>,
    /// Each finding the output leaves visible, with why.
    ///
    /// Ordered as [`withheld`](Self::withheld) is.
    pub disclosed: Vec<Disclosed>,
    /// Each decision a reviewer made about a finding, in the order made.
    pub decisions: Vec<Decision>,
    /// The content stripped from the document, by class.
    ///
    /// It names no part: a part stripped whole is not in the output, and its
    /// name could tell the recipient what it held.
    pub stripped: Vec<Stripped>,
    /// The English display name of each label a finding has, by id: `email
    /// address` for `email_address`.
    ///
    /// The PDF prints each label by this name, and a label with none prints
    /// as its id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<LabelRef, String>,
}

impl Certificate {
    /// The certificate of `report`, which anonymize wrote over `document` under
    /// `policies`, at `redacted_by`'s request; issued now.
    ///
    /// `catalog` is the request's, which names its labels: see
    /// [`labels`](Self::labels).
    #[must_use]
    pub fn issue(
        report: &AppliedReport,
        catalog: &LabelCatalog,
        document: DocumentRecord,
        policies: Vec<PolicyRecord>,
        context: DocumentContext,
        redacted_by: String,
    ) -> Self {
        let mut certificate = Self {
            document,
            report: ReportRecord {
                id: report.id(),
                digest: report.digest(),
            },
            policies,
            context,
            redacted_by,
            issued_at: Timestamp::now(),
            redacted_at: None,
            withheld: Vec::new(),
            disclosed: Vec::new(),
            decisions: Vec::new(),
            stripped: Vec::new(),
            labels: BTreeMap::new(),
        };
        let parts = report.parts();
        // `ids` walks in path order, so every issue orders findings alike.
        for (part, _) in parts.ids() {
            elide_runtime_core::each_modality!(|M| certificate.record::<M>(parts, part));
        }
        certificate.strip(parts);
        certificate.decisions.sort_by_key(|decision| decision.at);
        certificate.labels = certificate.label_names(catalog);
        certificate
    }

    /// Record the findings of `part`, if it holds modality `M`, in the order
    /// they sit in it.
    fn record<M: Modality>(&mut self, parts: Parts<'_>, part: &PartId) {
        let Ok(typed) = parts.get::<M>(part) else {
            return;
        };
        let mut entities: Vec<&Entity<M>> = typed.entities().iter().collect();
        entities.sort_by(|a, b| {
            a.location()
                .position_cmp(b.location())
                .then_with(|| a.id().cmp(&b.id()))
        });
        for entity in entities {
            let audit = entity.audit();
            let finding = || Finding {
                id: entity.id(),
                part: part.clone(),
                page: entity.location().page(),
                label: entity.label().clone(),
                class: entity.class(),
            };
            let disclosed = |why| Disclosed {
                finding: finding(),
                why,
            };
            match audit.visibility() {
                // Detection dropped it: never a finding.
                Visibility::Dropped => continue,
                Visibility::Withheld {
                    selection,
                    leak_profile,
                } => self.withheld.push(Withheld {
                    finding: finding(),
                    selection: selection.clone(),
                    leak_profile,
                }),
                Visibility::Kept { selection } => {
                    self.disclosed.push(disclosed(Disclosure::Kept {
                        selection: selection.clone(),
                    }));
                }
                Visibility::Suppressed => self.disclosed.push(disclosed(Disclosure::Suppressed)),
                Visibility::Unchosen => self.disclosed.push(disclosed(Disclosure::Unchosen)),
            }
            decisions(entity, &mut self.decisions);
            let redacted = audit
                .line()
                .find(|event| matches!(event.kind, AuditKind::Redacted(_)))
                .map(|event| event.timestamp);
            self.redacted_at = self.redacted_at.max(redacted);
        }
    }

    /// Count what `parts` stripped by class, in class order, leaving out a
    /// class with none.
    fn strip(&mut self, parts: Parts<'_>) {
        let mut counts: BTreeMap<_, usize> = BTreeMap::new();
        for item in parts.stripped() {
            *counts.entry(item.class).or_default() += item.count;
        }
        self.stripped = counts
            .into_iter()
            .filter_map(|(class, count)| {
                Some(Stripped {
                    class,
                    count: NonZeroUsize::new(count)?,
                })
            })
            .collect();
    }

    /// The English display name of each label a finding has: what [`labels`]
    /// holds.
    ///
    /// A label is named as `catalog` names it, or else as elide's built-ins
    /// do: a format labels flagged items whatever the request scoped, and a
    /// reviewer can include a finding under any label. Any other label is left
    /// out.
    ///
    /// [`labels`]: Self::labels
    fn label_names(&self, catalog: &LabelCatalog) -> BTreeMap<LabelRef, String> {
        let english = LanguageTag::english();
        self.findings()
            .filter_map(|finding| {
                let label = catalog
                    .get(&finding.label)
                    .or_else(|| builtin_catalog().get(&finding.label))?;
                let name = label.name(&english);
                (!name.is_empty()).then(|| (finding.label.clone(), name.to_owned()))
            })
            .collect()
    }

    /// Every finding, withheld then disclosed.
    pub(crate) fn findings(&self) -> impl Iterator<Item = &Finding> {
        self.withheld
            .iter()
            .map(|item| &item.finding)
            .chain(self.disclosed.iter().map(|item| &item.finding))
    }

    /// How `label` reads on the page: its display name, or its id when the
    /// certificate holds none.
    #[must_use]
    pub fn label_name<'a>(&'a self, label: &'a LabelRef) -> &'a str {
        self.labels
            .get(label)
            .map_or(label.as_str(), String::as_str)
    }

    /// How many findings detection or review made the redacted file
    /// withholds, by label: those with no [class].
    ///
    /// The counts the PDF's withheld table shows. Hidden content is counted by
    /// [`hidden_by_class`](Self::hidden_by_class).
    ///
    /// [class]: Finding::class
    #[must_use]
    pub fn withheld_by_label(&self) -> BTreeMap<&LabelRef, usize> {
        by_label(
            self.withheld
                .iter()
                .map(|item| &item.finding)
                .filter(|finding| finding.class.is_none()),
        )
    }

    /// How many findings detection or review made the redacted file leaves
    /// visible, by label: those with no [class].
    ///
    /// Counted whatever the reason: those no rule matched, those a reviewer
    /// suppressed, and those a policy kept. Per label, the sum of the rows the
    /// PDF's visible table shows for it.
    ///
    /// [class]: Finding::class
    #[must_use]
    pub fn disclosed_by_label(&self) -> BTreeMap<&LabelRef, usize> {
        by_label(
            self.disclosed
                .iter()
                .map(|item| &item.finding)
                .filter(|finding| finding.class.is_none()),
        )
    }

    /// The hidden content removed and kept, by class: what was stripped, and
    /// each flagged finding.
    ///
    /// The counts the PDF's hidden-content table shows.
    #[must_use]
    pub fn hidden_by_class(&self) -> BTreeMap<ContentClass, HiddenCount> {
        let mut counts: BTreeMap<ContentClass, HiddenCount> = BTreeMap::new();
        for stripped in &self.stripped {
            counts.entry(stripped.class).or_default().stripped += stripped.count.get();
        }
        for item in &self.withheld {
            if let Some(class) = item.finding.class {
                counts.entry(class).or_default().redacted += 1;
            }
        }
        for item in &self.disclosed {
            if let Some(class) = item.finding.class {
                counts.entry(class).or_default().kept += 1;
            }
        }
        counts
    }
}

/// How many items of one class of hidden content a certificate shows removed,
/// and how many kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HiddenCount {
    /// Stripped as the document was read, under the request's hidden-content
    /// policy.
    pub stripped: usize,
    /// Flagged, then removed whole: a reviewer removed it, or it held what the
    /// request looks for. No policy rule reaches a flagged item, so none is
    /// only masked.
    pub redacted: usize,
    /// Flagged, then left as it was: a reviewer kept it, or nothing marked it
    /// for removal.
    pub kept: usize,
}

impl HiddenCount {
    /// How many the redacted file no longer shows: stripped or redacted.
    #[must_use]
    pub fn removed(&self) -> usize {
        self.stripped + self.redacted
    }
}

/// How many of `findings` have each label.
fn by_label<'a>(findings: impl Iterator<Item = &'a Finding>) -> BTreeMap<&'a LabelRef, usize> {
    let mut counts = BTreeMap::new();
    for finding in findings {
        *counts.entry(&finding.label).or_default() += 1;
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

/// The applied report a certificate was read from, to check it against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReportRecord {
    /// The report's id.
    pub id: Uuid,
    /// The report's [digest], which the stored report must still have.
    ///
    /// [digest]: elide::report::AppliedReport::digest
    pub digest: AuditDigest,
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

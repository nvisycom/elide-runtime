#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

//! Layers on top of the [elide] toolkit. This crate adds
//! ready-to-run [`Policy`]s for common regulatory
//! postures (HIPAA §164.514, GDPR Article 9, PCI DSS, CCPA / CPRA)
//! so callers submit a template instead of authoring the
//! governance surface by hand.
//!
//! [elide]: elide
//!
//! ## Architecture
//!
//! [`PolicyTemplate`] enumerates the regulatory postures this
//! crate ships. Variants that admit more than one shipped posture
//! carry their axes as fields: e.g.
//! [`PolicyTemplate::PciDss`] carries a [`PciDssPart`] picking
//! between §3.5.1 PAN render (with a nested [`PciPanRender`]
//! choice) and §3.3.1 SAV erasure;
//! [`PolicyTemplate::GdprArticle9`] carries a
//! [`GdprArticle9Treatment`] picking erasure vs. pseudonymization
//! for the Article 9(2) lawful-basis case, plus a
//! [`GdprSensitiveScope`] widening the label set.
//!
//! [`PolicyTemplate::build`] materializes the picked variant
//! into a [`Template`]: the [`Policy`] carrying its
//! own inline [`LabelScope`]s, matched to how the engine
//! consumes it. Callers hand `template.policy` (as a
//! one-element slice via [`std::slice::from_ref`]) to
//! `Engine::analyze` / `Engine::anonymize`, or compose several
//! templates' policies into one slice when they want more than
//! one regulatory posture per request.
//!
//! Templates are plain data. Nothing is registered globally, and
//! no template constructor talks to the engine or hits I/O. A
//! caller wanting to diverge from the shipped operator (say,
//! swap the default [`TextRedaction::Remove`] for a
//! [`TextRedaction::Pseudonymize`] for retained analytics use)
//! mutates the returned [`Policy`] before submitting.
//!
//! Every [`Template`] carries a machine [`Template::id`]
//! (snake_case) distinct from its display [`Template::name`],
//! mirroring how elide's `Label` splits identity from display.
//! Plus its own [`Version`] and the [`Date`] the regulatory
//! text became effective, distinct from the runtime's release
//! version: a customer that must pin to a snapshot pins
//! [`Template::version`], not the crate version.
//!
//! [`Date`]: jiff::civil::Date
//! [`LabelScope`]: elide_runtime_governance::policy::LabelScope
//! [`Policy`]: elide_runtime_governance::policy::Policy
//! [`TextRedaction::Remove`]: elide_runtime_governance::redaction::TextRedaction::Remove
//! [`TextRedaction::Pseudonymize`]: elide_runtime_governance::redaction::TextRedaction::Pseudonymize
//! [`Version`]: semver::Version

mod template;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use self::template::{
    GdprArticle9Treatment, GdprSensitiveScope, HipaaAccountNumbers, HipaaDeidMethod, PciDssPart,
    PciPanRender, Template,
};
use self::template::{ccpa, gdpr, hipaa, pci};

/// A regulatory posture the runtime ships a [`Template`] for.
///
/// An object tagged by `kind`, like a [`Predicate`] or a
/// [`TextRedaction`]: a posture's options sit beside its `kind`, and
/// an option that is itself tagged nests.
///
/// `kind` names the posture, not a template's [`id`]: one posture
/// yields different templates depending on its options.
///
/// [`Predicate`]: elide_runtime_governance::policy::Predicate
/// [`TextRedaction`]: elide_runtime_governance::redaction::TextRedaction
/// [`id`]: Template::id
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(example = PolicyTemplate::HipaaDeidentification {
    method: HipaaDeidMethod::SafeHarbor,
    accounts: HipaaAccountNumbers::Standard,
})]
#[schemars(example = PolicyTemplate::PciDss {
    part: PciDssPart::PanRender { render: PciPanRender::HmacSha256 },
})]
pub enum PolicyTemplate {
    /// HIPAA §164.514 de-identification.
    HipaaDeidentification {
        /// Which §164.514 method to apply; [`HipaaDeidMethod`] sets
        /// out the tradeoff.
        method: HipaaDeidMethod,
        /// Which §(J) account-identifier labels to remove,
        /// [`standard`](HipaaAccountNumbers::Standard) by default.
        ///
        /// The default covers bank account, IBAN, and payment card.
        /// Pick [`extended`](HipaaAccountNumbers::Extended) to add crypto
        /// wallet addresses under the §(R) catch-all reading.
        #[serde(default)]
        accounts: HipaaAccountNumbers,
    },
    /// GDPR Article 9 special categories of personal data, optionally
    /// widened.
    ///
    /// `scope` can widen them with re-identification
    /// quasi-identifiers or Article 10 criminal-justice labels.
    GdprArticle9 {
        /// Which operator to apply to matches;
        /// [`GdprArticle9Treatment`] sets out the tradeoff.
        treatment: GdprArticle9Treatment,
        /// Which sensitive-data labels to cover,
        /// [`article9`](GdprSensitiveScope::Article9) by default.
        ///
        /// The default covers the nine Article 9(1) categories only.
        /// Pick [`article9_with_reid_hardening`] to add the
        /// quasi-identifier set, or [`article9_and10`] to also cover
        /// Article 10 criminal-justice data.
        ///
        /// [`article9_with_reid_hardening`]: GdprSensitiveScope::Article9WithReidHardening
        /// [`article9_and10`]: GdprSensitiveScope::Article9And10
        #[serde(default)]
        scope: GdprSensitiveScope,
    },
    /// PCI DSS, for stored-PAN rendering or Sensitive Authentication
    /// Data erasure.
    ///
    /// `part` picks between §3.5.1 stored-PAN render postures (with a
    /// nested [`PciPanRender`] choice) and §3.3.1 Sensitive
    /// Authentication Data erasure.
    PciDss {
        /// Which DSS subsection this template addresses;
        /// [`PciDssPart`] lists the shipped ones.
        part: PciDssPart,
    },
    /// CCPA "personal information" categories per Cal. Civ. Code
    /// §1798.140(v).
    ///
    /// Ships a `ccpa_personal_information` [`LabelScope`] naming the
    /// enumerated categories, plus a [`Policy`] using a
    /// [`label_in_scope`] predicate to erase every match. Customers
    /// commonly override the operator to [`pseudonymize`] where the
    /// retained data drives analytics.
    ///
    /// [`LabelScope`]: elide_runtime_governance::policy::LabelScope
    /// [`Policy`]: elide_runtime_governance::policy::Policy
    /// [`label_in_scope`]: elide_runtime_governance::policy::Predicate::LabelInScope
    /// [`pseudonymize`]: elide_runtime_governance::redaction::TextRedaction::Pseudonymize
    Ccpa,
}

impl PolicyTemplate {
    /// Materialize this variant into a fresh [`Template`], the same one
    /// on every call.
    ///
    /// Every id is derived from the template's own id, never
    /// generated.
    #[must_use]
    pub fn build(self) -> Template {
        match self {
            Self::HipaaDeidentification { method, accounts } => hipaa::template(method, accounts),
            Self::GdprArticle9 { treatment, scope } => gdpr::template(treatment, scope),
            Self::PciDss { part } => pci::template(part),
            Self::Ccpa => ccpa::template(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every template this crate ships, one per posture and option.
    fn every_template() -> Vec<Template> {
        let mut postures = vec![
            PolicyTemplate::Ccpa,
            PolicyTemplate::PciDss {
                part: PciDssPart::SavErase,
            },
        ];
        for &render in PciPanRender::ALL {
            postures.push(PolicyTemplate::PciDss {
                part: PciDssPart::PanRender { render },
            });
        }
        for &method in HipaaDeidMethod::ALL {
            for &accounts in HipaaAccountNumbers::ALL {
                postures.push(PolicyTemplate::HipaaDeidentification { method, accounts });
            }
        }
        for &treatment in GdprArticle9Treatment::ALL {
            for &scope in GdprSensitiveScope::ALL {
                postures.push(PolicyTemplate::GdprArticle9 { treatment, scope });
            }
        }
        postures.into_iter().map(PolicyTemplate::build).collect()
    }

    /// A shipped policy names the very template and version it came
    /// from, so a certificate's record of a policy's origin tells one
    /// variant from another.
    #[test]
    fn every_policy_names_its_own_template() {
        for template in every_template() {
            let origin = template
                .policy
                .template
                .as_ref()
                .unwrap_or_else(|| panic!("`{}` stamps no origin", template.id));
            assert_eq!(origin.id, template.id, "the origin names the template");
            assert_eq!(origin.version, template.version, "at its version");
        }
    }

    /// Distinct postures have distinct identities, for the template
    /// and for the policy it ships.
    #[test]
    fn every_template_and_policy_is_distinct() {
        let templates = every_template();
        let ids: std::collections::HashSet<_> = templates.iter().map(|t| t.id.clone()).collect();
        let policies: std::collections::HashSet<_> =
            templates.iter().map(|t| t.policy.id).collect();
        assert_eq!(ids.len(), templates.len(), "template ids collide");
        assert_eq!(policies.len(), templates.len(), "policy ids collide");
    }

    /// A template choice refuses a field it does not know, at either
    /// level: ignored, a misspelled option would quietly select the
    /// default posture instead of the one asked for.
    #[test]
    fn a_misspelled_option_is_refused() {
        let refused = |value: serde_json::Value| {
            serde_json::from_value::<PolicyTemplate>(value.clone())
                .expect_err(&format!("{value} is refused"))
                .to_string()
        };
        let hipaa = serde_json::json!({
            "kind": "hipaa_deidentification",
            "method": "safe_harbor",
            "acounts": "extended",
        });
        assert!(refused(hipaa).contains("acounts"));

        let pci = serde_json::json!({
            "kind": "pci_dss",
            "part": { "kind": "pan_render", "render": "hmac_sha256", "rendr": "truncate" },
        });
        assert!(refused(pci).contains("rendr"));

        // The nested choice is tagged by `kind`, like every other.
        let tagged_by_part = serde_json::json!({
            "kind": "pci_dss",
            "part": { "part": "pan_render", "render": "hmac_sha256" },
        });
        refused(tagged_by_part);

        // A part without options refuses one, as a part with them does.
        let sav = serde_json::json!({
            "kind": "pci_dss",
            "part": { "kind": "sav_erase", "render": "truncate" },
        });
        assert!(refused(sav).contains("render"));
    }

    /// Every schema example reads back as a template. schemars drops
    /// an example that fails to serialize, so the count is checked
    /// too.
    #[test]
    fn the_schema_examples_read_back() {
        let schema = schemars::schema_for!(PolicyTemplate).to_value();
        let examples = schema["examples"]
            .as_array()
            .unwrap_or_else(|| panic!("examples: {schema:#}"));
        assert_eq!(examples.len(), 2, "{examples:#?}");
        for example in examples {
            serde_json::from_value::<PolicyTemplate>(example.clone())
                .unwrap_or_else(|err| panic!("{example} reads back: {err}"));
        }
    }
}

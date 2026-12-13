//! HIPAA §164.514 de-identification.
//!
//! §164.514(b) offers two paths to de-identification: **Safe Harbor** (a fixed
//! rule set: remove eighteen identifier categories with age/date special
//! dispatch) and **Expert Determination** (a statistician-signed attestation of
//! "very small" re-identification risk). §164.514(e) then defines the **Limited
//! Data Set**: a narrower subtraction that keeps dates and coarse geography for
//! research handoffs governed by a Data Use Agreement.
//!
//! This module ships all three:
//!
//! - [`HipaaDeidMethod::SafeHarbor`]: every §164.514(b)(2) identifier removed.
//!   Ages ≥ 90 [`Clamp`]ed to `"90 or older"`, dates related to an individual
//!   [`GeneralizeDate`]d to the year, the remainder [`Remove`]d.
//! - [`HipaaDeidMethod::LimitedDataSet`]: the sixteen-identifier subtraction
//!   §164.514(e)(2) defines. Names, street address, contact info, IDs,
//!   biometrics, and other unique identifiers erase; dates, town/city, state,
//!   ZIP, and ages survive verbatim (the DUA is the caller's out-of-band
//!   obligation).
//! - [`HipaaDeidMethod::ExpertDetermination`]: a starting scaffold for
//!   §164.514(b)(1). Same 18-identifier label set as Safe Harbor, same age/date
//!   table dispatch, but the bulk terminal is [`Pseudonymize`] instead of
//!   [`Remove`] to preserve coreference across mentions (the analytics need
//!   that most Expert Determination processes target). Does not certify
//!   de-identification; a qualified statistician must still document that
//!   re-identification risk is "very small" under the applicable methodology.
//!
//! [`Clamp`]: elide_runtime_governance::redaction::TextRedaction::Clamp
//! [`Remove`]: elide_runtime_governance::redaction::TextRedaction::Remove
//! [`GeneralizeDate`]: elide_runtime_governance::redaction::TextRedaction::GeneralizeDate
//! [`HmacHash`]: elide_runtime_governance::redaction::TextRedaction::HmacHash
//! [`LabelScope`]: elide_runtime_governance::policy::LabelScope
//! [`Policy`]: elide_runtime_governance::policy::Policy
//! [`Predicated`]: elide_runtime_governance::policy::RuleDispatch::Predicated
//! [`Pseudonymize`]: elide_runtime_governance::redaction::TextRedaction::Pseudonymize
//! [`RuleDispatch`]: elide_runtime_governance::policy::RuleDispatch

use jiff::civil::Date;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Template;

mod account_numbers;
mod expert_determination;
mod limited_data_set;
mod safe_harbor;

pub use self::account_numbers::HipaaAccountNumbers;
use self::expert_determination::expert_determination_template;
use self::limited_data_set::limited_data_set_template;
use self::safe_harbor::safe_harbor_template;

/// §164.514 effective date (final Privacy Rule). Shared across all three
/// postures.
pub(super) const EFFECTIVE_DATE: Date = Date::constant(2003, 4, 14);

/// Which HIPAA §164.514 de-identification method to apply.
///
/// The tradeoff is analytic yield vs. downstream constraint:
///
/// - [`safe_harbor`][]: strips all eighteen identifier categories. No Data Use
///   Agreement or statistician required, but dates, coarse geography, and ages
///   ≥ 90 all disappear or collapse.
/// - [`limited_data_set`][]: narrower subtraction (§164.514(e)(2)) that keeps
///   dates, town/city, state, ZIP, and ages verbatim. Suitable for research and
///   public-health handoffs *only when* a Data Use Agreement governs the
///   recipient's use.
/// - [`expert_determination`] - starting scaffold for §164.514(b)(1). Same
///   label set as Safe Harbor with pseudonymization as the default terminal
///   (identity-preserving across mentions). **Does not certify
///   de-identification**: a qualified statistician must document that
///   re-identification risk is "very small" under the applicable methodology
///   before the output can be treated as de-identified.
///
/// [`expert_determination`]: Self::ExpertDetermination
/// [`safe_harbor`]: Self::SafeHarbor
/// [`limited_data_set`]: Self::LimitedDataSet
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HipaaDeidMethod {
    /// Safe Harbor de-identification per §164.514(b)(2).
    #[default]
    SafeHarbor,
    /// Limited Data Set per §164.514(e)(2), which requires a Data Use Agreement
    /// out-of-band.
    LimitedDataSet,
    /// Expert Determination scaffold for §164.514(b)(1), not a certification on
    /// its own.
    ///
    /// Requires a qualified statistician to document that re-identification
    /// risk is "very small": the shipped template alone does not certify
    /// de-identification.
    ExpertDetermination,
}

impl HipaaDeidMethod {
    /// Every shipped method, in widening-constraint order.
    ///
    /// Exhaustive by construction: adding a variant without adding it here
    /// leaves the `match` below non-exhaustive, so the compiler catches the
    /// omission rather than a test silently covering one fewer posture.
    pub const ALL: &[Self] = &[
        Self::SafeHarbor,
        Self::LimitedDataSet,
        Self::ExpertDetermination,
    ];

    /// Compile-time proof that [`ALL`] lists every variant. Never called.
    ///
    /// [`ALL`]: Self::ALL
    const fn _exhaustive(self) {
        match self {
            Self::SafeHarbor | Self::LimitedDataSet | Self::ExpertDetermination => {}
        }
    }
}

/// Build the §164.514 template for `method` at the given account tier.
/// Dispatched from [`crate::PolicyTemplate::HipaaDeidentification`].
pub(crate) fn template(method: HipaaDeidMethod, accounts: HipaaAccountNumbers) -> Template {
    match method {
        HipaaDeidMethod::SafeHarbor => safe_harbor_template(accounts),
        HipaaDeidMethod::LimitedDataSet => limited_data_set_template(accounts),
        HipaaDeidMethod::ExpertDetermination => expert_determination_template(accounts),
    }
}

/// `base` with the account tier folded in.
///
/// The tiers emit different label sets (`Extended` adds `crypto_address`), so
/// they must not share a template id: an audit keyed on one could not tell the
/// coverages apart. `Standard` is the default and appends nothing, so its ids
/// stay as originally shipped.
pub(super) fn template_id(base: &str, accounts: HipaaAccountNumbers) -> String {
    match accounts {
        HipaaAccountNumbers::Standard => base.to_owned(),
        HipaaAccountNumbers::Extended => format!("{base}_extended_accounts"),
    }
}

#[cfg(test)]
mod tests {
    use elide_runtime_governance::policy::RuleDispatch;
    use elide_runtime_governance::redaction::TextRedaction;

    use super::limited_data_set::LDS_LABELS;
    use super::safe_harbor::{SAFE_HARBOR_LABELS, SAFE_HARBOR_TABLE_LABELS};
    use super::*;

    #[test]
    fn safe_harbor_scope_covers_both_the_table_and_bulk_labels() {
        // The scope is what gets detected, so it must span the bulk
        // labels *and* the table-dispatched ones. Miss the table
        // labels and `age` is never found, so the Clamp never runs.
        //
        // The old invariant this test guarded (table labels absent
        // from the bulk-erase set) is now structural: the fallback
        // only ever sees labels no rule claimed, so rule order
        // cannot convert a Clamp into a Remove.
        let scope = template(HipaaDeidMethod::SafeHarbor, HipaaAccountNumbers::default())
            .policy
            .label_scope();
        for label in SAFE_HARBOR_TABLE_LABELS.iter().chain(SAFE_HARBOR_LABELS) {
            assert!(
                scope.contains(label),
                "scope must detect `{}`",
                label.as_str(),
            );
        }
    }

    #[test]
    fn safe_harbor_table_claims_age_and_dates_before_the_fallback() {
        // The table is the only rule; everything it does not claim
        // reaches the fallback. That makes the §(C) carve-out
        // structural rather than a matter of rule ordering.
        let policy = &template(HipaaDeidMethod::SafeHarbor, HipaaAccountNumbers::default()).policy;
        assert_eq!(policy.rules.len(), 1);
        assert!(
            matches!(&policy.rules[0].dispatch, RuleDispatch::Table { .. }),
            "age and dates must reach their generalizers via the table",
        );
        let fallback = policy
            .fallback
            .as_ref()
            .expect("Safe Harbor erases the rest of the scope via the fallback");
        assert!(matches!(fallback.text, Some(TextRedaction::Remove)));
    }

    #[test]
    fn safe_harbor_table_rule_dispatches_age_to_clamp_and_dates_to_generalize() {
        let RuleDispatch::Table { operators } =
            &template(HipaaDeidMethod::SafeHarbor, HipaaAccountNumbers::default())
                .policy
                .rules[0]
                .dispatch
        else {
            panic!("first rule must be Table dispatch");
        };
        let age = operators
            .iter()
            .find(|e| e.label.as_str() == "age")
            .expect("age entry present");
        assert!(matches!(
            age.action.text,
            Some(TextRedaction::Clamp { ceiling: Some(c), .. }) if (c - 90.0).abs() < f64::EPSILON,
        ));
        for date_label in ["date_of_birth", "individual_date"] {
            let entry = operators
                .iter()
                .find(|e| e.label.as_str() == date_label)
                .unwrap_or_else(|| panic!("{date_label} entry present"));
            assert!(matches!(
                entry.action.text,
                Some(TextRedaction::GeneralizeDate { .. }),
            ));
        }
    }

    #[test]
    fn standard_accounts_cover_the_traditional_section_j_set() {
        // The Standard tier is the reg's core §(J) reading:
        // bank accounts + IBAN + payment cards. Crypto is opt-in
        // via Extended (the §(R) catch-all reading).
        let labels = HipaaAccountNumbers::Standard.labels();
        for want in ["bank_account", "iban", "payment_card"] {
            assert!(
                labels.iter().any(|l| l.as_str() == want),
                "Standard tier must include §(J) label `{want}`",
            );
        }
        assert!(
            !labels.iter().any(|l| l.as_str() == "crypto_address"),
            "Standard tier is crypto-free (Extended adds it)",
        );
    }

    #[test]
    fn extended_accounts_add_crypto_to_the_standard_set() {
        let labels = HipaaAccountNumbers::Extended.labels();
        for want in ["bank_account", "iban", "payment_card", "crypto_address"] {
            assert!(
                labels.iter().any(|l| l.as_str() == want),
                "Extended tier must include §(J)/§(R) label `{want}`",
            );
        }
    }

    #[test]
    fn account_tier_lands_in_every_hipaa_method() {
        // Whichever method the caller picks (Safe Harbor, LDS,
        // Expert Determination), the account tier must widen the
        // policy's builtin label scope so the account labels are
        // eligible for the bulk rule.
        for &method in HipaaDeidMethod::ALL {
            let extended = template(method, HipaaAccountNumbers::Extended);
            for want in ["bank_account", "iban", "payment_card", "crypto_address"] {
                assert!(
                    extended
                        .policy
                        .label_scope()
                        .iter()
                        .any(|l| l.as_str() == want),
                    "{method:?} Extended must carry `{want}` in policy builtins",
                );
            }
            let standard = template(method, HipaaAccountNumbers::Standard);
            assert!(
                !standard
                    .policy
                    .label_scope()
                    .iter()
                    .any(|l| l.as_str() == "crypto_address"),
                "{method:?} Standard must not carry `crypto_address`",
            );
        }
    }

    #[test]
    fn limited_data_set_keeps_dates_ages_and_coarse_geography() {
        // The whole point of LDS is that dates, ages, and coarse
        // geography survive. If any of these ends up in the LDS
        // erase set, the template is broken.
        for survivor in [
            "age",
            "date_of_birth",
            "individual_date",
            "date_time",
            "postal_code",
        ] {
            assert!(
                !LDS_LABELS.iter().any(|l| l.as_str() == survivor),
                "LDS must not erase `{survivor}`: it's a survivor per §164.514(e)(2)",
            );
        }
    }

    #[test]
    fn limited_data_set_erases_both_address_shapes() {
        // §164.514(e)(2)(ii) excludes postal address information
        // other than town/city, state, and ZIP. If the recognizer
        // emits the coarse `address` blob rather than the split, a
        // full street address would otherwise survive under a
        // policy claiming §(e)(2) compliance.
        for erased in ["address", "street_address"] {
            assert!(
                LDS_LABELS.iter().any(|l| l.as_str() == erased),
                "LDS must erase `{erased}` per §164.514(e)(2)(ii)",
            );
        }
    }

    #[test]
    fn every_method_account_pair_has_a_distinct_identity() {
        // `Extended` adds `crypto_address` to the emitted labels,
        // so it must not share an identity with `Standard`: an
        // audit keyed on one could not tell the coverages apart.
        let mut seen = std::collections::HashSet::new();
        for &method in HipaaDeidMethod::ALL {
            for &accounts in HipaaAccountNumbers::ALL {
                let built = template(method, accounts);
                assert!(
                    seen.insert(built.id.to_string()),
                    "template id `{}` repeats across configurations",
                    built.id,
                );
                assert!(
                    seen.insert(built.policy.id.to_string()),
                    "policy UUID repeats for {method:?} / {accounts:?}",
                );
                for rule in &built.policy.rules {
                    assert!(
                        seen.insert(rule.id.to_string()),
                        "rule UUID repeats for {method:?} / {accounts:?}",
                    );
                }
            }
        }
    }

    #[test]
    fn every_method_ships_a_distinct_policy_identity() {
        let accounts = HipaaAccountNumbers::default();
        let sh = template(HipaaDeidMethod::SafeHarbor, accounts);
        let lds = template(HipaaDeidMethod::LimitedDataSet, accounts);
        let ed = template(HipaaDeidMethod::ExpertDetermination, accounts);
        // Distinct template ids and policy ids across all three
        //: audits key on these to tell the postures apart.
        for (a, b) in [(&sh, &lds), (&sh, &ed), (&lds, &ed)] {
            assert_ne!(a.id, b.id, "template ids must differ");
            assert_ne!(a.policy.id, b.policy.id, "policy ids must differ");
        }
    }

    #[test]
    fn expert_determination_pseudonymizes_the_rest_of_the_scope() {
        // The whole point of the ED scaffold vs Safe Harbor is
        // that the bulk terminal is Pseudonymize (identity-
        // preserving), not Remove.
        let fallback = template(
            HipaaDeidMethod::ExpertDetermination,
            HipaaAccountNumbers::default(),
        )
        .policy
        .fallback
        .expect("ED pseudonymizes the rest of the scope via the fallback");
        assert!(matches!(fallback.text, Some(TextRedaction::Pseudonymize)));
    }

    #[test]
    fn template_ids_are_stable_across_calls() {
        let accounts = HipaaAccountNumbers::default();
        for &method in HipaaDeidMethod::ALL {
            let a = template(method, accounts);
            let b = template(method, accounts);
            assert_eq!(a.id, b.id);
            assert_eq!(a.policy.id, b.policy.id);
            for (r_a, r_b) in a.policy.rules.iter().zip(b.policy.rules.iter()) {
                assert_eq!(r_a.id, r_b.id);
            }
        }
    }
}

//! [`TemplateOrigin`]: which shipped template a policy was built from.

use hipstr::HipStr;
use schemars::JsonSchema;
use semver::Version;
use serde::{Deserialize, Serialize};

/// The shipped template a [`Policy`] was built from, by id and version.
///
/// Records **provenance, not fidelity**. Templates are plain data
/// and callers are expected to mutate the returned policy before
/// submitting it (swapping an operator, widening a scope), so this
/// says "built from `hipaa_deid_safe_harbor` v1.0.0" and nothing
/// about whether the policy still matches what that template
/// ships. A reviewer who needs that rebuilds the template and
/// diffs.
///
/// A policy without one is hand-authored, not built from an unknown
/// template.
///
/// Both fields are needed: a policy built from v1 of a template
/// can differ materially from one built from v2 (a widened label
/// set, a changed operator), and an audit that records only the id
/// cannot tell the two apart.
///
/// [`Policy`]: super::Policy
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TemplateOrigin {
    /// The template's machine key, which stays stable across version
    /// bumps.
    ///
    /// For example `"hipaa_deid_safe_harbor"` or
    /// `"pci_dss_pan_hmac_sha256"`.
    #[schemars(with = "String")]
    pub id: HipStr<'static>,
    /// The template's own semver version, distinct from the runtime's
    /// release version.
    ///
    /// A shipped template bumps this when its labelset or operator
    /// dispatch changes.
    #[schemars(with = "String")]
    pub version: Version,
}

impl TemplateOrigin {
    /// An origin naming template `id` at `version`, for
    /// [`Policy::with_template`].
    ///
    /// [`Policy::with_template`]: super::Policy::with_template
    pub fn new(id: impl Into<HipStr<'static>>, version: Version) -> Self {
        Self {
            id: id.into(),
            version,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let origin = TemplateOrigin::new("hipaa_deid_safe_harbor", Version::new(1, 0, 0));
        let json = serde_json::to_string(&origin).expect("serialize");
        let back: TemplateOrigin = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(origin, back);
    }

    #[test]
    fn versions_distinguish_origins_sharing_an_id() {
        // The reason `version` is carried at all: two policies
        // built from different revisions of one template must not
        // compare equal.
        let v1 = TemplateOrigin::new("hipaa_deid_safe_harbor", Version::new(1, 0, 0));
        let v2 = TemplateOrigin::new("hipaa_deid_safe_harbor", Version::new(2, 0, 0));
        assert_ne!(v1, v2);
    }
}

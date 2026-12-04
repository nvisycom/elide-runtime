//! The [`Template`] value every template constructor returns:
//! the [`Policy`]s a caller submits, plus identity
//! metadata the engine records on every run driven by this
//! template.

pub(crate) mod ccpa;
pub(crate) mod gdpr;
pub(crate) mod hipaa;
pub(crate) mod pci;

use elide::redaction::Attribution;
use elide_runtime_governance::policy::{Policy, TemplateOrigin};
use hipstr::HipStr;
use jiff::civil::Date;
use schemars::JsonSchema;
use semver::Version;
use serde::{Deserialize, Serialize};
use uuid::{Uuid, uuid};

pub use self::gdpr::{GdprArticle9Treatment, GdprSensitiveScope};
pub use self::hipaa::{HipaaAccountNumbers, HipaaDeidMethod};
pub use self::pci::{PciDssPart, PciPanRender};

/// A regulatory posture packaged as engine-ready data.
///
/// Templates are plain data; a caller wanting to diverge from
/// the shipped defaults mutates the returned [`policy`]
/// before submitting. The engine never sees the [`Template`]
/// itself: only its [`policy`] via `Engine::analyze` /
/// `Engine::anonymize`. The policy carries its own
/// [`LabelScope`]s inline via [`Policy::scopes`].
///
/// # Identity
///
/// Three separate identity fields, mirroring how elide's
/// [`Label`] separates identity from display:
///
/// - [`id`]: the machine key (`"hipaa_deid_safe_harbor"`,
///   snake_case, ASCII, kebab-safe). Stable across template
///   version bumps. What audits, registries, and API paths key
///   on. Not a [`PolicyTemplate`] `kind`:
///   `hipaa_deid_safe_harbor` is what `{"kind":
///   "hipaa_deidentification", "method": "safe_harbor"}` builds.
/// - [`name`]: the short display string
///   (`"HIPAA Safe Harbor de-identification"`). What a customer
///   sees in a UI or a picker.
/// - [`description`]: optional longer prose for reviewers.
///
/// Plus [`version`] and [`effective_date`]:
///
/// - [`version`]: semver-tracked version of *this* template,
///   distinct from the crate's release version. A change to the
///   shipped labelset or operator dispatch bumps this field.
///   Multiple versions of the same [`id`] can coexist: a customer
///   transitioning between regulatory revisions might hold `v1` and
///   `v2` at once and pin per document class.
/// - [`effective_date`]: the date the regulatory text this
///   template encodes became effective (not the date the
///   template was authored). Reviewers reading an audit trail
///   check this against the run date to confirm the template
///   that fired was the one in force at the time.
///
/// [`Label`]: elide::entity::Label
/// [`LabelScope`]: elide_runtime_governance::policy::LabelScope
/// [`Policy`]: elide_runtime_governance::policy::Policy
/// [`Policy::scopes`]: elide_runtime_governance::policy::Policy::scopes
/// [`PolicyTemplate`]: crate::PolicyTemplate
/// [`description`]: Self::description
/// [`effective_date`]: Self::effective_date
/// [`id`]: Self::id
/// [`name`]: Self::name
/// [`policy`]: Self::policy
/// [`version`]: Self::version
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Template {
    /// Machine key: snake_case, ASCII, kebab-safe, and stable across
    /// version bumps.
    ///
    /// Audits and registries key on this.
    #[schemars(with = "String")]
    pub id: HipStr<'static>,
    /// Short human-readable display string.
    #[schemars(with = "String")]
    pub name: HipStr<'static>,
    /// Semver version; [`semver::Version`] gives its parse and
    /// comparison semantics.
    #[schemars(with = "String")]
    pub version: Version,
    /// The date the regulatory text this template encodes became
    /// effective.
    #[schemars(with = "String")]
    pub effective_date: Date,
    /// Optional longer prose for reviewers, `None` when the short
    /// `name` says enough.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub description: Option<HipStr<'static>>,
    /// The [`Policy`] this template encodes, carrying its own
    /// [`LabelScope`]s inline.
    ///
    /// A caller composing several regulatory postures in one request
    /// submits multiple templates and unions their policies into the
    /// engine's `&[Policy]` slice.
    ///
    /// [`LabelScope`]: elide_runtime_governance::policy::LabelScope
    /// [`Policy`]: elide_runtime_governance::policy::Policy
    pub policy: Policy,
}

/// A [`Cited`] attribution for a rule or scope.
///
/// Shorthand for the struct-variant literal, which every shipped
/// template writes and which reads poorly inline at the call
/// sites.
///
/// [`Cited`]: Attribution::Cited
pub(crate) fn cited(
    authority: &'static str,
    citation: &'static str,
    rationale: &'static str,
) -> Attribution {
    Attribution::cited(authority, citation)
        .with_rationale(rationale)
        .into()
}

impl Template {
    /// The template `id` at `version`, effective from
    /// `effective_date`, shipping `policy`.
    ///
    /// Stamps `policy` with this template as its origin, from the same
    /// `id` and `version`, so a policy taken out of its template still
    /// names exactly the template it came from. A template's identity
    /// is therefore written once: a variant's id cannot drift from the
    /// origin its policy records.
    pub(crate) fn new(
        id: impl Into<HipStr<'static>>,
        name: impl Into<HipStr<'static>>,
        version: Version,
        effective_date: Date,
        mut policy: Policy,
    ) -> Self {
        let id = id.into();
        policy.template = Some(TemplateOrigin::new(id.clone(), version.clone()));
        Self {
            id,
            name: name.into(),
            version,
            effective_date,
            description: None,
            policy,
        }
    }

    /// The template, described by `description`.
    #[must_use]
    pub(crate) fn with_description(mut self, description: impl Into<HipStr<'static>>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// The id of the policy the template `template` ships: derived from
/// the template's own id, so every posture has a distinct,
/// reproducible policy identity.
pub(crate) fn policy_id(template: &str) -> Uuid {
    derived_id(&format!("{template}:policy"))
}

/// Namespace for every identity this crate derives.
///
/// A fixed, arbitrary UUID: v5 guarantees that the same
/// `(namespace, name)` always yields the same UUID, so ids stay
/// stable across builds, and a private namespace keeps them from
/// colliding with any other v5 scheme a deployment runs.
const TEMPLATE_NAMESPACE: Uuid = uuid!("018f5a2c-0000-7000-8000-000000000000");

/// A stable UUID derived from `name`.
///
/// Configuration axes that change a template's emitted labels must
/// change its identity too: `accounts` and `scope` alter which
/// labels a policy covers, and an audit keyed on a shared UUID
/// could not tell the coverages apart. Feeding every axis into the
/// name means each distinct posture gets a distinct, reproducible
/// identity without hand-assigning a constant per combination.
pub(crate) fn derived_id(name: &str) -> Uuid {
    Uuid::new_v5(&TEMPLATE_NAMESPACE, name.as_bytes())
}

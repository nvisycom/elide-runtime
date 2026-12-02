use elide_runtime_governance::policy::{LabelScope, Policy};
use elide_runtime_governance::redaction::{ModalityRedactions, TextRedaction};
use semver::Version;

use super::super::policy_id;
use super::{
    EFFECTIVE_DATE, GdprSensitiveScope, Template, article_9_attribution,
    article_9_group_description, template_id,
};

/// Group name Pseudonymize's bulk rule references. Separate name
/// from Erase's scope so audits distinguish the two postures by
/// scope name alone.
const PSEUDONYMIZE_SCOPE_NAME: &str = "gdpr_article_9_pseudonymize";

/// Machine key for this posture, before the scope is folded in.
const PSEUDONYMIZE_ID: &str = "gdpr_article_9_pseudonymize";

pub(super) fn template(scope: GdprSensitiveScope) -> Template {
    Template::new(
        template_id(PSEUDONYMIZE_ID, scope),
        "GDPR Article 9 special categories: pseudonymize",
        Version::new(1, 0, 0),
        EFFECTIVE_DATE,
        policy(scope),
    )
    .with_description(
        "Pseudonymize the nine categories of personal data Article 9(1) treats as special. \
             Requires an Article 9(2) lawful-basis carve-out established out-of-band. \
             `scope` widens coverage with re-identification quasi-identifiers \
             and Article 10 criminal-justice labels.",
    )
}

fn policy(scope: GdprSensitiveScope) -> Policy {
    Policy::new(
        policy_id(&template_id(PSEUDONYMIZE_ID, scope)),
        "gdpr-article-9-pseudonymize",
    )
    .with_description(
        "Pseudonymize every Article 9(1) special-category entity (identity-preserving \
             surrogate). Requires an Article 9(2) lawful-basis carve-out established \
             out-of-band; the template does not verify or record the basis.",
    )
    .with_scopes(vec![label_scope(scope)])
    // No rules: the whole scope gets one treatment.
    .with_fallback(ModalityRedactions::text_and_cells(
        TextRedaction::Pseudonymize,
    ))
}

fn label_scope(scope: GdprSensitiveScope) -> LabelScope {
    LabelScope {
        name: PSEUDONYMIZE_SCOPE_NAME.into(),
        description: Some(article_9_group_description().into()),
        attribution: Some(article_9_attribution()),
        labels: scope.labels(),
    }
}

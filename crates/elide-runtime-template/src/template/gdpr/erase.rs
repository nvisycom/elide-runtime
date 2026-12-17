use elide_runtime_governance::policy::{LabelScope, Policy};
use elide_runtime_governance::redaction::Fallback;
use semver::Version;

use super::super::policy_id;
use super::{
    EFFECTIVE_DATE, GdprSensitiveScope, Template, article_9_attribution,
    article_9_group_description, template_id,
};

/// Group name Erase's bulk rule references.
const ERASE_SCOPE_NAME: &str = "gdpr_article_9_erase";

/// Machine key for this posture, before the scope is folded in.
const ERASE_ID: &str = "gdpr_article_9_erase";

pub(super) fn template(scope: GdprSensitiveScope) -> Template {
    Template::new(
        template_id(ERASE_ID, scope),
        "GDPR Article 9 special categories: erase",
        Version::new(1, 0, 0),
        EFFECTIVE_DATE,
        policy(scope),
    )
    .with_description(
        "Erase the nine categories of personal data Article 9(1) treats as special. \
             `scope` widens coverage with re-identification quasi-identifiers \
             and Article 10 criminal-justice labels.",
    )
}

fn policy(scope: GdprSensitiveScope) -> Policy {
    // No rules: the whole scope gets one treatment.
    Policy::new(
        policy_id(&template_id(ERASE_ID, scope)),
        "gdpr-article-9-erase",
        Fallback::default(),
    )
    .with_description(
        "Erase every Article 9(1) special-category entity by default. The posture for \
             callers without an Article 9(2) lawful-basis carve-out.",
    )
    .with_scopes(vec![label_scope(scope)])
}

fn label_scope(scope: GdprSensitiveScope) -> LabelScope {
    LabelScope {
        name: ERASE_SCOPE_NAME.into(),
        description: Some(article_9_group_description().into()),
        attribution: Some(article_9_attribution()),
        labels: scope.labels(),
    }
}

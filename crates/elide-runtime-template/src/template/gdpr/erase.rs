use elide_runtime_governance::policy::{LabelScope, Policy};
use elide_runtime_governance::redaction::{ModalityRedactions, TextRedaction};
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
    Policy::new(
        policy_id(&template_id(ERASE_ID, scope)),
        "gdpr-article-9-erase",
    )
    .with_description(
        "Erase every Article 9(1) special-category entity by default. The posture for \
             callers without an Article 9(2) lawful-basis carve-out.",
    )
    .with_scopes(vec![label_scope(scope)])
    // No rules: the whole scope gets one treatment.
    .with_fallback(ModalityRedactions::text_and_cells(TextRedaction::Remove))
}

fn label_scope(scope: GdprSensitiveScope) -> LabelScope {
    LabelScope {
        name: ERASE_SCOPE_NAME.into(),
        description: Some(article_9_group_description().into()),
        attribution: Some(article_9_attribution()),
        labels: scope.labels(),
    }
}

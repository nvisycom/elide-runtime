//! The hidden content a review removes, which the provider's anonymizers
//! redact.
//!
//! The review decides which flagged items go; the provider turns that into
//! redaction. The two meet here, so neither depends on the other. A reviewer's
//! preview of the same plan is [`PendingReport::hidden_content`].
//!
//! [`PendingReport::hidden_content`]: crate::PendingReport::hidden_content

use std::collections::HashSet;
use std::sync::Arc;

use elide::entity::LabelCatalog;
use elide::report::Report;
use elide_runtime_review::HiddenContentPlan;
use uuid::Uuid;

/// The flagged hidden content the review of `report` removes, against
/// `catalog`: what the provider's anonymizers remove, keeping every other
/// flagged item whole.
pub(super) fn removals(report: &Report, catalog: &LabelCatalog) -> Arc<HashSet<Uuid>> {
    Arc::clone(HiddenContentPlan::new(report, catalog).removed())
}

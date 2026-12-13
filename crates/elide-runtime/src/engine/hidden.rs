//! Hidden content: [`Engine::hidden_content`], the preview a reviewer decides
//! from, and the removals anonymize redacts by.
//!
//! The review decides which flagged items go; the provider turns that into
//! redaction. The two meet here, so neither depends on the other.

use std::collections::HashSet;
use std::sync::Arc;

use elide::Result;
use elide::entity::LabelCatalog;
use elide::report::Report;
use elide_runtime_governance::compile_catalog;
use elide_runtime_governance::policy::Policy;
use elide_runtime_review::{HiddenContentPlan, HiddenItem};
use uuid::Uuid;

use super::Engine;
use crate::audit::Audit;

impl Engine {
    /// Every hidden-content item in `audit`, and what anonymize would do with
    /// it under `policies`.
    ///
    /// Analyze makes each metadata field and collaboration item (comment,
    /// comment author, tracked change) an entity. An item is removed when the
    /// policies' catalog declares its label, when a recognizer found something
    /// in its value, or when a reviewer removed it; every other item is kept
    /// whole. This is the plan anonymize applies, worked out the same way, so
    /// what a reviewer is shown is what happens.
    ///
    /// A reviewer changes it through [`EditSet::hidden`]: remove an item, keep
    /// one, or remove all. Call this again after applying those edits to see
    /// the result.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] if `policies` cannot compile a catalog, as
    /// analyze would.
    ///
    /// [`EditSet::hidden`]: crate::review::EditSet::hidden
    /// [`Configuration`]: elide::ErrorKind::Configuration
    pub fn hidden_content(&self, audit: &Audit, policies: &[Policy]) -> Result<Vec<HiddenItem>> {
        let catalog = compile_catalog(policies, &audit.replay.recognition)?;
        Ok(HiddenContentPlan::new(&audit.report, &catalog).into_items())
    }
}

/// The flagged hidden content the review of `report` removes, against
/// `catalog`: what the provider's anonymizers remove, keeping every other
/// flagged item whole.
pub(super) fn removals(report: &Report, catalog: &LabelCatalog) -> Arc<HashSet<Uuid>> {
    Arc::clone(HiddenContentPlan::new(report, catalog).removed())
}

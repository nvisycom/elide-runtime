//! [`PendingReport::hidden_content`]: the hidden content a reviewer decides
//! about, and what anonymize does with each item.

use elide::Result;
use elide_runtime_governance::compile_catalog;
use elide_runtime_governance::policy::Policy;
use elide_runtime_review::{HiddenContentPlan, HiddenItem};

use super::PendingReport;

impl PendingReport {
    /// Every hidden-content item in the report, and what anonymize would do
    /// with it under `policies`.
    ///
    /// Analyze makes each item of the hidden content the request flags (a
    /// property, a comment, a tracked change) an entity. An item is removed when the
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
    pub fn hidden_content(&self, policies: &[Policy]) -> Result<Vec<HiddenItem>> {
        let catalog = compile_catalog(policies, &self.replay.recognition)?;
        Ok(HiddenContentPlan::new(&self.report, &catalog).into_items())
    }
}

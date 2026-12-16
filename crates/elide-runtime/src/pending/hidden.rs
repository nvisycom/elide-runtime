//! [`PendingReport::hidden_content`]: the hidden content a reviewer decides
//! about, and what anonymize does with each item.

use elide::Result;
use elide_runtime_governance::compile_catalog;
use elide_runtime_governance::policy::Policy;
use elide_runtime_review::{EditSet, HiddenContentPlan, HiddenItem};

use super::PendingReport;

impl PendingReport {
    /// Every hidden-content item in the report, and what anonymize would do
    /// with it under `policies`.
    ///
    /// Analyze makes each item of the hidden content the request flags (a
    /// property, a comment, a tracked change) an entity. An item is removed
    /// when the policies' catalog declares its label, when a recognizer found
    /// something in its value, or when a reviewer removed it; every other item
    /// is kept whole. This is the plan anonymize applies, worked out the same way, so
    /// what a reviewer is shown is what happens.
    ///
    /// A reviewer changes it through [`EditSet::hidden`]: remove an item, keep
    /// one, or remove all. Call this again after applying those edits to see
    /// the result, or [`hidden_content_after`] to preview them unapplied.
    ///
    /// # Errors
    ///
    /// Returns [`Configuration`] if `policies` cannot compile a catalog, as
    /// analyze would.
    ///
    /// [`EditSet::hidden`]: crate::review::EditSet::hidden
    /// [`hidden_content_after`]: Self::hidden_content_after
    /// [`Configuration`]: elide::ErrorKind::Configuration
    pub fn hidden_content(&self, policies: &[Policy]) -> Result<Vec<HiddenItem>> {
        let catalog = compile_catalog(policies, &self.replay.recognition)?;
        Ok(HiddenContentPlan::new(&self.report, &catalog).into_items())
    }

    /// [`hidden_content`] as it would read once `edits` were applied, leaving
    /// the report as it is.
    ///
    /// For a host that keeps a review's decisions apart from the report until
    /// anonymize: it previews them without applying and storing them first.
    /// The edits are checked as [`EditSet::apply`] checks them.
    ///
    /// # Errors
    ///
    /// Returns what [`hidden_content`] returns, or the [`EditError`] applying
    /// `edits` would, as an elide error.
    ///
    /// [`hidden_content`]: Self::hidden_content
    /// [`EditSet::apply`]: crate::review::EditSet::apply
    /// [`EditError`]: crate::review::EditError
    pub fn hidden_content_after(
        &self,
        policies: &[Policy],
        edits: &EditSet,
    ) -> Result<Vec<HiddenItem>> {
        let catalog = compile_catalog(policies, &self.replay.recognition)?;
        let mut report = self.report.clone();
        // No item says who decided, so the reviewer named here shows nowhere.
        edits.apply(&mut report, "preview")?;
        Ok(HiddenContentPlan::new(&report, &catalog).into_items())
    }
}

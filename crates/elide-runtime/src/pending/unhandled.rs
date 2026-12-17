//! [`Unhandled`]: a detection no policy acted on.

use elide::audit::AuditKindTag;
use uuid::Uuid;

use super::PendingReport;

/// One detection no policy acted on, as [`PendingReport::unhandled`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unhandled {
    /// The entity that survived.
    pub entity_id: Uuid,
    /// The modality it belongs to.
    pub modality: &'static str,
    /// What it was detected as.
    pub label: String,
}

impl PendingReport {
    /// Entities no policy acted on: a preview, read on the pending report
    /// analyze returns.
    ///
    /// An entity here was detected, was not suppressed, and had no operator
    /// picked for it, so it would pass into the output with nothing recording
    /// why. Every policy's fallback covers every modality, so the cause is a
    /// label the request introduced that no policy scopes. Keyed on the missing
    /// pick rather than a missing redaction, so a value an operator chose to
    /// keep is not a gap.
    ///
    /// Analyze picks for every detection a policy covers; an entity a reviewer
    /// adds is picked only at anonymize, so it reads here until then. After
    /// anonymize, its [certificate] discloses each as [`Unchosen`].
    ///
    /// [`Unchosen`]: crate::certificate::Disclosure::Unchosen
    /// [certificate]: crate::certificate::Certificate
    #[must_use]
    pub fn unhandled(&self) -> Vec<Unhandled> {
        // Every part, nested ones too: an unscoped label can turn up
        // in a DOCX's embedded image as well as in its body.
        self.report
            .parts()
            .entities()
            .filter(|found| {
                let entity = found.entity();
                // The pick on the entity's own line: one an absorbed
                // detection carried in is not what it is picked for
                // now.
                !entity.is_suppressed()
                    && !entity
                        .line()
                        .any(|event| event.tag() == AuditKindTag::Selected)
            })
            .map(|found| Unhandled {
                entity_id: found.entity().id(),
                modality: found.modality(),
                label: found.entity().label().as_str().to_owned(),
            })
            .collect()
    }
}

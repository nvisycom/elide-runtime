//! [`Unhandled`]: a detection no policy acted on.

use elide::audit::AuditKindTag;
use elide::report::PartEntity;
use uuid::Uuid;

use super::Audit;

/// One detection no policy acted on, as [`Audit::unhandled`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unhandled {
    /// The entity that survived.
    pub entity_id: Uuid,
    /// The modality it belongs to.
    pub modality: &'static str,
    /// What it was detected as.
    pub label: String,
}

impl Audit {
    /// Entities no policy acted on: a preview, read on the audit analyze
    /// returns.
    ///
    /// An entity here was detected, was not suppressed, and had no operator
    /// picked for it, so it would pass into the output with nothing recording
    /// why. The usual cause is a rule naming an operator for one modality and
    /// not the entity's. Keyed on the missing pick rather than a missing
    /// redaction, so a value an operator chose to keep is not a gap.
    ///
    /// Analyze picks for every detection a policy covers; an entity a reviewer
    /// adds is picked only at anonymize, so it reads here until then. After
    /// anonymize, the applied report's [certificate] discloses each as
    /// [`Unmatched`].
    ///
    /// [`Unmatched`]: elide::certificate::Disclosure::Unmatched
    /// [certificate]: elide::report::AppliedReport::certificate
    #[must_use]
    pub fn unhandled(&self) -> Vec<Unhandled> {
        // Every part, nested ones too: a DOCX's embedded image is
        // where a text-only policy leaves something behind.
        self.report
            .parts()
            .entities()
            .filter(|PartEntity { entity, .. }| {
                // The pick on the entity's own line: one an absorbed
                // detection carried in is not what it is picked for
                // now.
                !entity.is_suppressed()
                    && !entity
                        .line()
                        .any(|event| event.tag() == AuditKindTag::Selected)
            })
            .map(
                |PartEntity {
                     modality, entity, ..
                 }| Unhandled {
                    entity_id: entity.id(),
                    modality,
                    label: entity.label().as_str().to_owned(),
                },
            )
            .collect()
    }
}

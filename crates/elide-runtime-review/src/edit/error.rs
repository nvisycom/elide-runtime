//! [`EditError`]: why an edit set cannot be applied to a report.
//!
//! Structured rather than a formatted string, because the caller
//! that hits one is usually answering an HTTP request: it needs the
//! entity to point at and the reason to classify, not prose to
//! re-parse.

use core::fmt;

use elide::modality::Modality;
use elide::{Error, ErrorKind};
use uuid::Uuid;

/// Why an [`EditSet`](super::EditSet) cannot be applied to a report: a
/// contradiction, a bad target, or a refusal.
///
/// Both variants name the entity at fault, so a caller answering a
/// request can point the reviewer at the edit to fix. Who made that
/// edit is not here: the caller still holds the set it submitted,
/// and the entity plus the operation names identify the pair.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EditError {
    /// Two edits answer the same question about one entity
    /// differently.
    ///
    /// Two labels for one retag, say. Neither can be preferred
    /// without discarding a decision a reviewer made, so the set is
    /// rejected instead.
    Contradiction {
        /// The entity both edits name.
        entity_id: Uuid,
        /// The modality whose bucket holds them.
        modality: &'static str,
        /// The operation seen first.
        earlier: &'static str,
        /// The operation that contradicts it.
        later: &'static str,
    },
    /// An add names a part the report does not hold *for this
    /// modality*.
    ///
    /// The path is unknown, or a real one holding another medium.
    /// Rejected rather than skipped for the same reason as an
    /// unknown target: landing drops an add whose part does not
    /// resolve, as another modality or not at all, so the addition
    /// would vanish and the reviewer would be told it landed.
    UnknownPart {
        /// The part path the edit names within the document, empty
        /// for the document's own content.
        part: Vec<String>,
        /// The modality the add carries, which is what the part was
        /// searched for.
        modality: &'static str,
    },
    /// An edit names an entity the report does not hold.
    ///
    /// The id is stale, or filed under the wrong modality.
    /// Rejected rather than skipped: applying is silent about a
    /// target it cannot find, so a reviewer would be told their
    /// decision took effect when the document says otherwise.
    UnknownTarget {
        /// The entity the edit names.
        entity_id: Uuid,
        /// The modality bucket it was filed under, which is where
        /// the report was searched.
        modality: &'static str,
    },
    /// A hidden-content decision names an id that is not a
    /// hidden-content item on the report.
    ///
    /// The id is stale, or names a detection rather than a metadata
    /// field or collaboration item. Rejected for the same reason as an
    /// unknown target: removing or keeping it would do nothing, and
    /// the reviewer would be told it did.
    NotHiddenContent {
        /// The id the decision names.
        entity_id: Uuid,
    },
    /// An add, retag, or suppress names a hidden-content item.
    ///
    /// Such an item is decided through the set's `hidden` decisions
    /// alone. Rejected rather than applied beside them: suppressing an
    /// item while also removing it answers what happens to it twice.
    HiddenContentItem {
        /// The item's id.
        entity_id: Uuid,
        /// The modality bucket the edit was filed under.
        modality: &'static str,
    },
    /// elide refused the review the edits make, so none of them is
    /// applied.
    ///
    /// The cause is no actor named, a report changed since the edits
    /// were made against it, or a review policy declining an edit.
    /// elide checks every edit before it records any.
    Refused {
        /// What kind of failure elide reported.
        kind: ErrorKind,
        /// elide's account of it.
        message: String,
    },
}

impl EditError {
    /// The entity this error is about, when it names one.
    #[must_use]
    pub fn entity_id(&self) -> Option<Uuid> {
        match self {
            Self::Contradiction { entity_id, .. }
            | Self::UnknownTarget { entity_id, .. }
            | Self::NotHiddenContent { entity_id }
            | Self::HiddenContentItem { entity_id, .. } => Some(*entity_id),
            // An add names no entity: the engine mints the id when
            // the edit lands.
            Self::UnknownPart { .. } | Self::Refused { .. } => None,
        }
    }

    /// A contradiction between two edits on `M`.
    pub(crate) fn contradiction<M: Modality>(
        entity_id: Uuid,
        earlier: &'static str,
        later: &'static str,
    ) -> Self {
        Self::Contradiction {
            entity_id,
            modality: M::NAME,
            earlier,
            later,
        }
    }

    /// Two hidden-content decisions answering one item differently.
    pub(crate) fn hidden_contradiction(
        entity_id: Uuid,
        earlier: &'static str,
        later: &'static str,
    ) -> Self {
        Self::Contradiction {
            entity_id,
            modality: "hidden_content",
            earlier,
            later,
        }
    }

    /// An edit on `M` naming an entity the report does not hold.
    pub(crate) fn unknown_target<M: Modality>(entity_id: Uuid) -> Self {
        Self::UnknownTarget {
            entity_id,
            modality: M::NAME,
        }
    }
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Contradiction {
                entity_id,
                modality,
                earlier,
                later,
            } => write!(
                f,
                "{modality} entity `{entity_id}` carries contradictory edits: \
                 `{earlier}` and `{later}` answer the same question differently. \
                 Send one.",
            ),
            Self::UnknownPart { part, modality } if part.is_empty() => write!(
                f,
                "the document's own content is not `{modality}`: name the \
                 embedded part the addition belongs to.",
            ),
            Self::UnknownPart { part, modality } => write!(
                f,
                "no `{modality}` part `{}` in this report: the add names \
                 a part the document does not carry, or one holding a \
                 different medium.",
                part.join(" / "),
            ),
            Self::UnknownTarget {
                entity_id,
                modality,
            } => write!(
                f,
                "no {modality} entity `{entity_id}` in this report: the id is \
                 stale, or the edit is filed under the wrong modality.",
            ),
            Self::NotHiddenContent { entity_id } => write!(
                f,
                "`{entity_id}` is not a hidden-content item in this report: the \
                 id is stale, or names a detection rather than a metadata field \
                 or collaboration item.",
            ),
            Self::HiddenContentItem {
                entity_id,
                modality,
            } => write!(
                f,
                "{modality} entity `{entity_id}` is a hidden-content item: decide it \
                 through `hidden` (remove, keep, or remove all), not as a {modality} edit.",
            ),
            Self::Refused { message, .. } => write!(f, "the review was refused: {message}"),
        }
    }
}

impl core::error::Error for EditError {}

impl From<EditError> for Error {
    /// So a caller with no interest in the distinction can use `?`
    /// against elide's own error type.
    fn from(error: EditError) -> Self {
        let kind = match &error {
            EditError::Refused { kind, .. } => *kind,
            _ => ErrorKind::Configuration,
        };
        Self::new(kind, error.to_string())
    }
}

impl From<Error> for EditError {
    fn from(error: Error) -> Self {
        Self::Refused {
            kind: error.kind(),
            message: error.to_string(),
        }
    }
}

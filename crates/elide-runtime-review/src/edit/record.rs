//! [`Edit`]: one change a reviewer makes to an analyzed document.
//!
//! Three operations, in two groups.
//!
//! [`Add`] records a detection recognition missed. It is not a
//! judgement about a detection — it *is* one, sourced from a human
//! instead of a recognizer, so it carries no entity id and lands on
//! the report beside the automatic hits.
//!
//! [`Retag`] and [`Suppress`] each name an existing entity and
//! correct what recognition said about it: a wrong label, a clipped
//! span, or a false positive.
//!
//! Which operator runs is not among them. elide re-resolves
//! operators from live policy at apply time, and the `ComponentId`
//! a pick records carries a name and version but no configuration — so a reviewer's
//! operator choice has nowhere to live on a report. Changing what
//! redacts an entity means changing the policy.
//!
//! # Composing
//!
//! Edits are a list rather than one-per-entity, because they feed
//! independent channels: `Retag` corrects *what a detection is*,
//! while `Suppress` decides *what happens to it*. Retagging an
//! entity and suppressing it are both legitimate at once.
//!
//! Within one channel, two different answers are a contradiction
//! rather than a refinement, so
//! [`EditSet::validate`](crate::EditSet::validate) rejects them
//! instead of letting one silently win. Composable pairs merge:
//! two retags setting different fields become one, and a repeated
//! suppress is a duplicate rather than a conflict.
//!
//! [`Add`]: Edit::Add
//! [`Retag`]: Edit::Retag
//! [`Suppress`]: Edit::Suppress

use elide::entity::LabelRef;
use elide_runtime_governance::modality::RedactableModality;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One change to an analyzed document: an add, a retag, or a suppress.
///
/// An [`add`](Self::Add) carries no id because the entity does not
/// exist yet; the engine mints one when the edit is applied, so a
/// client cannot collide with a real detection or shadow an existing
/// entity.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[serde(bound = "M::Redaction: Serialize + for<'a> Deserialize<'a>, \
                  M::Location: Serialize + for<'a> Deserialize<'a>")]
#[schemars(bound = "M: JsonSchema, M::Redaction: JsonSchema, M::Location: JsonSchema")]
#[schemars(rename = "{M}Edit")]
pub enum Edit<M: RedactableModality> {
    /// A detection recognition missed.
    Add(Add<M>),
    /// A correction to what an existing detection is or covers.
    Retag(Retag<M>),
    /// A false positive, to be left alone.
    Suppress(Suppress),
}

/// A detection recognition missed, which a reviewer adds to the report.
///
/// Recorded on the report with human provenance, so it is never
/// mistaken for an automatic hit, then redacted under the policy set
/// like any other entity: an added label the policy does not cover
/// is left alone.
///
/// Carries no entity id — the entity does not exist yet, and the
/// engine mints one when the edit is applied, so a client cannot
/// collide with a real detection or shadow an existing entity.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[serde(bound = "M::Location: Serialize + for<'a> Deserialize<'a>")]
#[schemars(bound = "M: JsonSchema, M::Location: JsonSchema")]
#[schemars(rename = "{M}Add")]
pub struct Add<M: RedactableModality> {
    /// What the reviewer says this is.
    pub label: LabelRef,
    /// Where it sits, in the coordinates of the part it joins.
    ///
    /// Each medium addresses its own way: text a span of UTF-8 byte
    /// offsets into the decoded stream, images a bounding box, audio a
    /// time span, tabular a row and column. A DOCX's
    /// `word/document.xml` text belongs to the document part itself,
    /// not to a nested one.
    ///
    /// Text makes that a choice between two shapes. A caller with a
    /// decoded offset sends a [`Detected`] location, which always
    /// carries a span; one holding only raw file bytes or a
    /// rendered region — a reviewer selecting text in a PDF, say —
    /// sends a [`Marked`] one, which carries no span and is
    /// reverse-resolved by the engine. A location carrying neither a
    /// span nor an anchor is unrepresentable, so there is no
    /// names-nothing case to handle — a zero-length span is still a
    /// span, and still reports [`is_empty`].
    ///
    /// The other three media have no such choice: their
    /// coordinates are the only way in.
    ///
    /// [`Detected`]: elide::modality::text::Detected
    /// [`Marked`]: elide::modality::text::Marked
    /// [`is_empty`]: elide::modality::text::TextLocation::is_empty
    #[schemars(
        description = "Where it sits, in the coordinates of the part it joins: a \
        span of UTF-8 byte offsets into the decoded text, a bounding box in an image, a time \
        span in audio, a row and column in a table. A DOCX's `word/document.xml` text \
        belongs to the document part itself, not to a nested one.\n\n\
        Text takes one of two shapes, told apart by whether it carries a `span`. A caller \
        with a decoded offset sends a `Detected` location (`kind` `inline`, `source` or \
        `rendered`), which always carries a span. One holding only raw file bytes or a \
        rendered region, such as a reviewer selecting text in a PDF, sends a `Marked` one \
        (`kind` `source` with `refs`, or `rendered` with `page` and `rects`), which carries no span and \
        is resolved by the engine. A zero-length span is still a span."
    )]
    pub location: M::Location,
    /// The part this belongs to, as its path within the document;
    /// empty for its own content.
    ///
    /// `["word/media/image1.png"]` names media it embeds. Empty is the
    /// common case, and is left out of the wire form.
    ///
    /// Nested media needs this: the report holds an embedded image
    /// as its own part, and an addition to one has nowhere to go
    /// without naming it. Text usually does not — a source
    /// reference already names the part it came from, alongside the
    /// raw range.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub part: Vec<String>,
    /// Why the reviewer made this edit, when they said, shown on the
    /// certificate as written.
    ///
    /// The certificate goes to whoever the redacted document is
    /// handed, so this should say why, never quote what was withheld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Correct what an existing detection *is* or *covers*, then redact it
/// as corrected.
///
/// The policy set decides that redaction, as for any entity: the
/// reviewer fixes recognition's mistake rather than overriding its
/// consequence. Retagging into a label the policy does not cover
/// leaves the entity alone, exactly as if it had been detected that
/// way — which is why it is auditable rather than a mutable field.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[serde(bound = "M::Location: Serialize + for<'a> Deserialize<'a>")]
#[schemars(bound = "M: JsonSchema, M::Location: JsonSchema")]
#[schemars(rename = "{M}Retag")]
pub struct Retag<M: RedactableModality> {
    /// The entity being corrected.
    pub id: Uuid,
    /// The corrected label, when recognition got it wrong.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<LabelRef>,
    /// The corrected location, when the span clipped the value or
    /// ran past it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<M::Location>,
    /// Why the reviewer made this edit, when they said, shown on the
    /// certificate as written.
    ///
    /// The certificate goes to whoever the redacted document is
    /// handed, so this should say why, never quote what was withheld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Leave this entity alone: a reviewer calling it a false positive.
///
/// It keeps its place and its provenance; the redaction pass skips
/// it. Recorded as a `Manual` event, so *who* decided and *why* is
/// auditable rather than the detection silently disappearing.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Suppress {
    /// The entity to leave alone.
    pub id: Uuid,
    /// Why the reviewer made this edit, when they said, shown on the
    /// certificate as written.
    ///
    /// The certificate goes to whoever the redacted document is
    /// handed, so this should say why, never quote what was withheld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl<M: RedactableModality> Edit<M> {
    /// The entity this edit names, or `None` for an [`Add`], whose
    /// entity does not exist yet.
    ///
    /// [`Add`]: Edit::Add
    #[must_use]
    pub fn target(&self) -> Option<Uuid> {
        match self {
            Self::Add(_) => None,
            Self::Retag(e) => Some(e.id),
            Self::Suppress(e) => Some(e.id),
        }
    }

    /// The wire name of this edit's operation: `add`, `retag`, or
    /// `suppress`.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Add(_) => "add",
            Self::Retag(_) => "retag",
            Self::Suppress(_) => "suppress",
        }
    }

    /// Which channel this edit writes to.
    ///
    /// Two edits sharing a channel are two answers to one question;
    /// two on different channels compose.
    #[must_use]
    pub(crate) fn channel(&self) -> Channel {
        match self {
            Self::Add(_) => Channel::Add,
            Self::Retag(_) => Channel::Identity,
            Self::Suppress(_) => Channel::Outcome,
        }
    }

    /// Why the reviewer made this edit, or `None` when they did not
    /// say.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Add(e) => e.reason.as_deref(),
            Self::Retag(e) => e.reason.as_deref(),
            Self::Suppress(e) => e.reason.as_deref(),
        }
    }
}

/// What an edit decides about an entity.
///
/// Edits on different channels compose; two on the same channel are
/// a contradiction unless they merge cleanly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Channel {
    /// Records a new detection. Never conflicts: each names its own
    /// entity.
    Add,
    /// What the detection *is*: its label and span.
    Identity,
    /// What *happens* to it: skipped, or redacted with an operator.
    Outcome,
}

impl<M: RedactableModality> Edit<M> {
    /// Whether `later` refines this edit rather than disagreeing
    /// with it.
    ///
    /// Only asked of two edits on the same channel and entity;
    /// different channels always compose.
    pub(crate) fn merges_with(&self, later: &Self) -> bool {
        match (self, later) {
            // Two retags compose when they set disjoint fields: one
            // fixing the label and one fixing the span are a single
            // correction split across two edits. Both setting the
            // same field are two answers.
            (Self::Retag(a), Self::Retag(b)) => {
                let same_label = a.label.is_some() && b.label.is_some();
                let same_location = a.location.is_some() && b.location.is_some();
                !same_label && !same_location
            }
            // The same call made twice. A retrying client is not a
            // contradicting one.
            (Self::Suppress(_), Self::Suppress(_)) => true,
            // Two operators, or an operator against a suppression:
            // no midpoint exists.
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use elide::modality::text::Text;
    use serde_json::json;

    use super::Edit;

    /// The error `value` fails to parse as a text edit with.
    fn refused(value: serde_json::Value) -> String {
        serde_json::from_value::<Edit<Text>>(value)
            .expect_err("an unknown field must be refused")
            .to_string()
    }

    #[test]
    fn an_edit_is_tagged_by_kind() {
        let id = uuid::Uuid::now_v7();
        let edit: Edit<Text> =
            serde_json::from_value(json!({ "kind": "suppress", "id": id })).expect("parses");
        assert_eq!(edit.target(), Some(id));
    }

    #[test]
    fn a_misspelled_field_is_refused_not_ignored() {
        // Ignored, a retag carrying only a misspelled label would
        // parse as a retag that changes nothing.
        let id = uuid::Uuid::now_v7();
        assert!(
            refused(json!({ "kind": "retag", "id": id, "lable": "email_address" }))
                .contains("lable")
        );
        assert!(refused(json!({ "kind": "suppress", "id": id, "reasn": "x" })).contains("reasn"));
    }
}

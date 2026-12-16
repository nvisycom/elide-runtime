//! The content a certificate shows stripped, counted by kind.

use std::num::NonZeroUsize;

use elide::content::ContentKind;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How many items of one kind of content were stripped.
///
/// It serializes as `{ kind, count }`, as the report's stripped items do but
/// with no part: a part stripped whole is not in the output, and its name could
/// tell the recipient what it held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Stripped {
    /// The kind stripped.
    pub kind: ContentKind,
    /// How many items were stripped, across every part: never none, since a
    /// kind nothing was stripped of is not listed.
    pub count: NonZeroUsize,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_stripped_count_names_its_kind() {
        let stripped = Stripped {
            kind: ContentKind::Comment,
            count: NonZeroUsize::new(2).unwrap(),
        };
        let value = serde_json::to_value(stripped).unwrap();
        assert_eq!(value, json!({"kind": "comment", "count": 2}));
        assert_eq!(serde_json::from_value::<Stripped>(value).unwrap(), stripped);
    }

    #[test]
    fn a_stripped_count_of_zero_is_refused() {
        let zero = json!({"kind": "comment", "count": 0});
        assert!(serde_json::from_value::<Stripped>(zero).is_err());
    }
}

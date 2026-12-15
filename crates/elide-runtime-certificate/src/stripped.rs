//! The content a certificate shows stripped, counted by class.

use std::borrow::Cow;

use elide::content::{ContentCategory, ContentClass};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// How many items of one class of content were stripped.
///
/// It serializes as `{ category, class, count }`, the class's [category]
/// beside it, as the report's stripped items do, but with no part: a part
/// stripped whole is not in the output, and its name could tell the recipient
/// what it held.
///
/// [category]: ContentClass::category
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stripped {
    /// The class stripped.
    pub class: ContentClass,
    /// How many items were stripped, across every part.
    pub count: usize,
}

/// [`Stripped`] as it is written.
#[derive(Serialize, Deserialize)]
struct Wire {
    category: ContentCategory,
    class: ContentClass,
    count: usize,
}

impl Serialize for Stripped {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Wire {
            category: self.class.category(),
            class: self.class,
            count: self.count,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Stripped {
    /// Deserialize from `{ category, class, count }`, refusing a `category`
    /// that is not the class's, or a count of zero.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = Wire::deserialize(deserializer)?;
        if wire.category != wire.class.category() {
            return Err(D::Error::custom(format!(
                "stripped class `{}` is not of category `{}`",
                wire.class, wire.category
            )));
        }
        if wire.count == 0 {
            return Err(D::Error::custom(format!(
                "stripped class `{}` has no count",
                wire.class
            )));
        }
        Ok(Self {
            class: wire.class,
            count: wire.count,
        })
    }
}

impl JsonSchema for Stripped {
    fn schema_name() -> Cow<'static, str> {
        "Stripped".into()
    }

    fn schema_id() -> Cow<'static, str> {
        concat!(module_path!(), "::Stripped").into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "How many items of one class of content were stripped.",
            "type": "object",
            "properties": {
                "category": generator.subschema_for::<ContentCategory>(),
                "class": generator.subschema_for::<ContentClass>(),
                "count": { "type": "integer", "minimum": 1 },
            },
            "required": ["category", "class", "count"],
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_stripped_count_names_its_category() {
        let stripped = Stripped {
            class: ContentClass::Comment,
            count: 2,
        };
        let value = serde_json::to_value(stripped).unwrap();
        assert_eq!(
            value,
            json!({"category": "collaboration", "class": "comment", "count": 2})
        );
        assert_eq!(serde_json::from_value::<Stripped>(value).unwrap(), stripped);
    }

    #[test]
    fn a_stripped_count_of_zero_or_a_wrong_category_is_refused() {
        let zero = json!({"category": "collaboration", "class": "comment", "count": 0});
        assert!(serde_json::from_value::<Stripped>(zero).is_err());
        let wrong = json!({"category": "metadata", "class": "comment", "count": 1});
        assert!(serde_json::from_value::<Stripped>(wrong).is_err());
    }
}

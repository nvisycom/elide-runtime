//! [`Replay`]: what analyze ran under that anonymize runs under
//! again.

use elide_runtime_governance::recognition::Recognition;
use elide_runtime_provider::{CodecParams, DocumentContext, RequestContext};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What analyze ran under that anonymize runs under again, unchanged.
///
/// The caller does not pass it twice, so it cannot pass it
/// differently.
///
/// Each would otherwise leave a detection unredacted: entities sit at
/// offsets into one decode, and a custom label anonymize does not
/// know resolves to nothing. Which recognizers ran is not here:
/// anonymize runs none.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Replay {
    /// What the caller asserted about the document: languages,
    /// jurisdictions, tags.
    pub context: DocumentContext,
    /// The vocabularies the request introduced: labels elide does
    /// not ship, and how they were found.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recognition: Vec<Recognition>,
    /// How the document was decoded.
    pub codec: CodecParams,
}

impl From<&RequestContext> for Replay {
    fn from(request: &RequestContext) -> Self {
        Self {
            context: request.context.clone(),
            recognition: request.recognition.clone(),
            codec: request.codec,
        }
    }
}

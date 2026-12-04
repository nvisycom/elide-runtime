//! [`BentoOcr`]: a [`Backend`] backed by the
//! `elide-ocr` BentoML service.
//!
//! Wire contract: `POST /recognize` accepts a batched list of
//! requests (each carrying base64-encoded image bytes + a
//! confidence threshold) and returns the matching list of
//! responses. Each response is a `Page -> Block -> Line -> Word`
//! tree; elide's [`Layout`] is a flat list of [`LayoutRegion`]s, so
//! this backend emits at the deepest level with content — words where
//! they exist, and the block or line itself where its children are
//! empty, which the contract permits. Per-call correlation IDs
//! propagate as `x-request-id` headers when set.
//!
//! Wire types live in the private `request` (outgoing) and
//! `response` (incoming) submodules; only the public
//! [`BentoOcr`] backend is part of this crate's API.
//!
//! [`Backend`]: elide_core::backend::Backend
//! [`Layout`]: elide_image::modality::Layout
//! [`LayoutRegion`]: elide_image::modality::LayoutRegion

mod request;
mod response;
#[allow(dead_code, reason = "Typify emits helpers not used by every schema")]
#[allow(
    clippy::type_complexity,
    reason = "Typify preserves fixed-size geometry tuples"
)]
mod wire;

use std::time::Duration;

use bentoml::{Client, Endpoint};
use elide_core::Result;
use elide_core::audit::recognition::ModelId;
use elide_core::backend::Backend;
use elide_image::ocr::{OcrRequest, OcrResponse};
use hipstr::HipStr;
use uuid::Uuid;

use self::wire::{OcrInput, OcrOutput, OcrRequest as WireOcrRequest};
use crate::error::BentoError;

const ROUTE: &str = "recognize";

/// BentoML OCR backend: text recognition over an `elide-ocr` service.
///
/// Owns a cached [`Endpoint`] pointing at the `elide-ocr`
/// `/recognize` route, plus the per-deployment model id (named
/// on every response it decodes) and a default per-word
/// confidence threshold (the service drops anything weaker before
/// returning).
#[derive(Debug, Clone)]
pub struct BentoOcr {
    /// Pre-built endpoint at the `/recognize` route. Cloned per
    /// call so per-request headers (`x-request-id`) layer onto a
    /// fresh instance without rebuilding the route.
    /// Kept past construction so readiness can be probed: `/readyz` is a
    /// service-level endpoint, not a route, and `Endpoint` does not expose the
    /// client it was built from.
    client: Client,
    endpoint: Endpoint,
    /// Service-side model identifier each response names.
    model_id: HipStr<'static>,
    /// Default confidence floor sent on every request; the service
    /// drops weaker per-word recognitions before responding.
    default_threshold: f32,
}

impl BentoOcr {
    /// Build from a service URL and the deployment's model id.
    ///
    /// The default per-word confidence threshold is `0.0`, which
    /// filters nothing and matches the service's own default; use
    /// [`with_default_threshold`] to override it.
    ///
    /// [`with_default_threshold`]: Self::with_default_threshold
    pub fn new(base_url: impl Into<String>, model_id: impl Into<HipStr<'static>>) -> Result<Self> {
        let client = Client::builder()
            .with_base_url(base_url)
            .build()
            .map_err(BentoError::Transport)?;
        Ok(Self {
            endpoint: client.endpoint(ROUTE),
            client,
            model_id: model_id.into(),
            default_threshold: 0.0,
        })
    }

    /// Wait for the service to report itself ready, or give up after
    /// `timeout`.
    ///
    /// Construction does not connect, so the first call to a service that is
    /// still loading its model fails as a transport error — and the window is
    /// not small: these services bind the port before the model is loaded, and
    /// a restarted container spends ~9s reloading it. A caller that starts
    /// alongside the service should wait here rather than discover this one
    /// failed request at a time.
    ///
    /// Not called from [`new`](Self::new): construction stays non-async and
    /// free, so a caller that already knows the service is up pays nothing,
    /// and one that does not chooses its own deadline.
    pub async fn wait_until_ready(&self, timeout: Duration, interval: Duration) -> Result<()> {
        self.client
            .wait_until_ready(timeout, interval)
            .await
            .map_err(BentoError::Transport)?;
        Ok(())
    }

    /// Override the per-request default per-word confidence
    /// threshold.
    #[must_use]
    pub fn with_default_threshold(mut self, threshold: f32) -> Self {
        self.default_threshold = threshold;
        self
    }

    /// Send one batched `/recognize` POST end-to-end: encode
    /// each [`OcrRequest`] to its wire form, POST the batch
    /// (layering `x-request-id` when any request carries a
    /// correlation id), decode the wire responses back to
    /// [`OcrResponse`]s.
    async fn post_recognize(
        &self,
        requests: &[OcrRequest],
    ) -> Result<Vec<OcrResponse>, BentoError> {
        let body: Vec<WireOcrRequest> = requests
            .iter()
            .map(|r| WireOcrRequest::from_request(r, self.default_threshold))
            .collect::<Result<_, _>>()?;
        // Always sent, generated when the caller has none: the id is what ties
        // a service-side log line or rejection to the job that caused it, and
        // without one the service logs `req_id=None` for every call — which is
        // exactly when that correlation is wanted. A generated id does not
        // reach back to a caller's own job, but it still groups the service's
        // own records for one call.
        let request_id = requests
            .iter()
            .find_map(|r| r.correlation_id)
            .unwrap_or_else(Uuid::new_v4);
        let endpoint = self
            .endpoint
            .clone()
            .with_request_id(request_id.to_string());
        let wire: OcrOutput = endpoint
            .invoke(&OcrInput { requests: body })
            .await
            .map_err(BentoError::Transport)?;
        wire.0
            .into_iter()
            .map(|response| response.decode(self.model()))
            .collect()
    }
}

impl BentoOcr {
    /// The model each response names: the one this deployment
    /// configured.
    fn model(&self) -> ModelId {
        ModelId::new(self.model_id.clone())
    }
}

impl Backend for BentoOcr {
    type Request = OcrRequest;
    type Response = OcrResponse;

    async fn call(&self, request: Self::Request) -> Result<OcrResponse> {
        // One request in, so exactly one response out. `pop` alone would
        // take the last of a longer list and hide the contract violation.
        let responses = self.post_recognize(&[request]).await?;
        let [response] = <[OcrResponse; 1]>::try_from(responses).map_err(|responses| {
            BentoError::Protocol(format!(
                "bento ocr returned {} responses for 1 request",
                responses.len(),
            ))
        })?;
        Ok(response)
    }

    /// Overridden: the `elide-ocr` service takes a batch in one POST, so the
    /// whole slice goes in a single round trip rather than the default's
    /// sequential fan-out over [`call`](Self::call).
    ///
    /// Responses come back in request order. An empty batch makes no call.
    ///
    /// The slice is sent as one POST, however long it is: the service splits
    /// it into its own batch windows server-side. One POST must still finish
    /// inside the service's request timeout, so a caller coalescing a whole
    /// document wraps this in `elide::backend::limit::BatchChunked` to
    /// spread it over several requests.
    async fn call_batch(&self, requests: Vec<OcrRequest>) -> Result<Vec<OcrResponse>> {
        if requests.is_empty() {
            return Ok(Vec::new());
        }
        let responses = self.post_recognize(&requests).await?;
        if responses.len() != requests.len() {
            return Err(BentoError::Protocol(format!(
                "bento ocr returned {} responses for {} requests",
                responses.len(),
                requests.len(),
            ))
            .into());
        }
        Ok(responses)
    }
}

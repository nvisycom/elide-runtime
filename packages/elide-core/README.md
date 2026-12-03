# elide-core

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

The wire contract the inference services share, and what any replacement for them must meet.

## Overview

Not a service: no `bentofile.yaml`, no serve target, only the shapes
both sides agree on. The NER, OCR, and speech-to-text services all
depend on it, so each HTTP contract is defined once, as versioned
Pydantic models:

- [`elide_core.ner.v1`](src/elide_core/ner/v1): entities with a label,
  a score, and character offsets.
- [`elide_core.ocr.v1`](src/elide_core/ocr/v1.py): a
  `Page → Block → Line → Word` hierarchy, each with an axis-aligned
  `BoundingBox` and an optional polygon.
- [`elide_core.stt.v1`](src/elide_core/stt/v1.py): base64 audio in;
  segments out, with millisecond timings, an optional speaker, the
  language, a confidence, and the words.

It also carries what every service shares beside its model: the
readiness probe the container healthcheck runs, the warmers' logging,
the service logger and request correlation id, and the build steps
every image applies.

## The contract

| Service | Endpoint | Request | Response | Positions |
| :-- | :-- | :-- | :-- | :-- |
| [NER](../elide-ner) | `POST /recognize` | `{"requests": [...]}` | array | Unicode code points |
| [OCR](../elide-ocr) | `POST /recognize` | `{"requests": [...]}` | array | image pixels |
| [STT](../elide-stt) | `POST /transcribe` | `{"request": {...}}` | object | integer milliseconds |

Each envelope is named consistently, `NerInput`/`NerOutput`,
`OcrInput`/`OcrOutput`, and `SttInput`/`SttOutput`, and field names are
snake_case in Python, JSON, and Rust alike. Each service's README has a
worked request and response.

Three things are easy to get wrong:

- **The envelopes differ.** NER and OCR batch concurrent calls, so
  their bodies wrap a list under `requests`. STT does not, since one
  long clip would hold short ones behind it, so it takes one object
  under `request`. The wrong envelope returns a `400` naming the
  missing field.
- **Positions are the source's own.** NER offsets count code points,
  not bytes; OCR boxes are pixels from the top-left; STT timings are
  whole milliseconds. The Rust adapters convert them into elide's
  types, and a replacement must not normalize them first.
- **Readiness lags liveness.** Every service also serves `GET /healthz`
  (the process is up) and `GET /readyz` (the model is loaded), which can
  be minutes apart on a cold start. Gate traffic on `/readyz`.

## Bringing your own inference

The shipped services are one implementation of the contract, not the
contract itself. Any HTTP service reproducing it is a drop-in
replacement, whether self-hosted weights, another model family, Triton
behind a shim, or something hand-written. It needs no BentoML and no
Python; only the wire shape matters.

A deployment points at a replacement by URL, with no code change:

```toml
[[recognizers.ner]]
name = "my-own-ner"
kind = "bento"
base_url = "http://my-own-ner:8080"
model = "whatever-you-run"
```

`kind = "bento"` selects the client that speaks this contract and says
nothing about what runs behind the URL. The same holds for
`[[enrichers.ocr]]` and `[[enrichers.stt]]`.

## What every model must meet

A default model, or a replacement for one, must meet these before its
accuracy is worth comparing. Each service's README adds its own.

- **Self-hosted, and offline once warmed.** Request content is the
  sensitive data being redacted, so the default never sends it to a
  third party, and a warmed cache serves the model with the network
  unavailable. Hosted engines exist for operators who accept that trade,
  as separate adapters
  ([Textract](../../crates/adapter/elide-aws-textract),
  [Document AI](../../crates/adapter/elide-google-document-ai),
  [Deepgram](../../crates/adapter/elide-deepgram),
  [Pioneer](../../crates/adapter/elide-pioneer-gliner)), never as these
  services.
- **Licensed for commercial use.** Apache-2.0, MIT, or CC-BY with
  attribution. A licence that limits commercial use, by revenue or
  otherwise, disqualifies a model however good it is.
- **Viable on CPU.** The published images are CPU-only, and running the
  defaults must not need a GPU.
- **Pinned weights.** A deployment loads the same weights tomorrow as
  today: a hash-checked asset, a full commit, or a library version that
  pins both. Only OCR meets this today; the NER and STT defaults resolve
  their Hub repositories at the latest commit when the warmer runs.
- **A runtime the image can carry.** One Python process beside BentoML.
  A model needing its own serving stack, such as vLLM or NeMo, has to
  justify that stack as well as its accuracy.
- **Output the runtime can locate.** The runtime redacts where the model
  says the data is. A model returning plausible text without a faithful
  location, or text that is not in the source, is unusable.
- **The deployment's languages, across all three.** A document passes
  through OCR and then NER, so a language one service reads and the next
  was not trained on is a gap even when each model is fine alone.

Accuracy is then measured on what redaction needs: a model that reads
95% of words but misses the names is worse here than one that reads 93%
and gets them all, so each evaluation scores the sensitive tokens apart.

## Service layout

Every service follows the same layout:

```text
elide_<task>/
├── service.py              # BentoML entry point and HTTP error mapping
├── warm.py                 # standalone model-cache preparation
├── inference/
│   ├── pipeline.py         # input preparation and inference orchestration
│   ├── validation.py       # input checks and shared validation errors
│   └── backends/           # factory, Protocol, and model implementations
└── runtime/
    ├── config.py           # validated, immutable environment settings
    ├── metrics.py          # Prometheus instruments
    └── image.py            # BentoML build configuration
```

Importing a package is cheap: a backend factory picks one
implementation and imports its model library only when it builds the
engine. Handlers are synchronous, since inference blocks on CPU or GPU
work, and BentoML runs them in its thread pool. Metrics report work
size and rejection reasons, and request ids correlate a service's logs
with its caller. No service logs input content.

Weights are not baked into the images. A one-shot warmer per service
downloads them into a cache volume the service mounts read-only, and
every service runs with `HF_HUB_OFFLINE=1`, which only its warmer turns
off, so once warm it loads from disk and never calls the Hub. See
[`docker/`](../../docker) for why, and how.

## Changing the contract

The Python models are authoritative. JSON Schema, shared fixtures, and
the Rust wire types in [`elide-bentoml`](../../crates/adapter/elide-bentoml)
are generated from them together and committed as
[contract snapshots](../../contracts); the Rust conversions into elide's
types stay handwritten. Change the models, then regenerate:

```sh
uv run python scripts/gen_contracts.py
```

CI fails if the generated files drift, and runs both languages' tests
against the same fixtures. A change to offset units, geometry, or
timing needs new fixtures even when the JSON types stay the same.

Contracts are versioned per module (`ner.v1`, `ocr.v1`, `stt.v1`), not
per release. An additive optional field can stay in `v1`; a breaking
change lands as `v2` beside it, so a service and its client can migrate
independently.

A new backend implements its task's Protocol and joins the backend
registry. Its loading, output projection, and cache warming must agree:
adding it to the registry alone does not teach the warmer a new model
family.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

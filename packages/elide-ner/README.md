# elide-ner

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Self-hosted, schema-driven NER for personal data, wrapping GLiNER2, published as `ghcr.io/nvisycom/elide-ner`.

## Overview

`NerService` extracts entity spans from text. Each request names the
labels to find, each optionally steered by a description, so one
deployed model answers whatever vocabulary the runtime sends. The
response carries spans with Unicode character offsets and confidence
scores.

Labels are model-native: the service returns what the model emits and
maps nothing onto a shared taxonomy. Mapping, policy, and redaction are
the runtime's. The service owns model execution and the
[`elide_core.ner.v1`](../elide-core/src/elide_core/ner/v1) contract,
and [any service speaking it](../elide-core#bringing-your-own-inference)
can replace this one.

The service logs request ids and counts only, never input text or the
spans it found.

## Endpoint

`POST /recognize` takes a list under `requests`, since BentoML batches
concurrent callers. Each item carries non-empty `text`, a `schema` with
at least one unique label, and an optional `threshold`, which an
entity's own threshold overrides:

```json
{"requests": [
  {"text": "Ada Lovelace, ada@example.com",
   "schema": {"entities": [{"label": "person"}, {"label": "email"}]},
   "threshold": 0.5}
]}
```

The response is an array of `NerResponse`, in request order. Each
carries the spans, the `model_id`, and the encoder `tokens` used.

Offsets count Unicode code points into the original text, start
inclusive and end exclusive, with no normalization. For `Łódź Ada`, the
span for `Ada` is `5..8` on the wire and `8..11` in UTF-8 bytes; the
[Rust adapter](../../crates/adapter/elide-bentoml/src/ner/response.rs)
converts them, checking bounds and the matched text.

## Choosing the model

Beyond [what every model must meet](../elide-core#what-every-model-must-meet),
this service needs:

- **Labels chosen per request**, each steerable by a description. A
  model with a fixed label set needs a deployment, or a retraining, per
  set.
- **Exact spans in the original text**: offsets at the characters
  matched, unnormalized. Generated or paraphrased text has no location.
- **Personal data in particular.** Names, addresses, identifiers, and
  contact details are what the runtime redacts, so a model tuned for
  them is worth more than a general one with better scores on news.
- **Short inputs on CPU, in batches**: sentences and paragraphs from
  concurrent callers, within 4 GiB.

### Options considered

| Option | Licence | Languages | Verdict |
|---|---|---|---|
| **`fastino/gliner2-privacy-filter-PII-multi`** (GLiNER2, 205M) | Apache-2.0 | en, fr, es, de, it, pt, nl | **Chosen.** Labels and descriptions per request, tuned on 42 personal-data types |
| `urchade/gliner_multi_pii-v1` (GLiNER v1) | Apache-2.0 | en, fr, de, es, pt, it | The same zero-shot idea on an older architecture without GLiNER2's schema; lower in the comparison below |
| `openai/privacy-filter` (1.4B) | Apache-2.0 | not stated | About seven times the size for CPU inference, and lower in the comparison below |
| `nvidia/gliner-PII` | NVIDIA Open Model Licence | en | English only, under a bespoke licence |
| Fixed-label token classifiers (BERT NER, spaCy) | Various | Various | Every new entity type is a training job |
| [Presidio](https://github.com/microsoft/presidio) | MIT | Various | Patterns plus a fixed-label model; the runtime already runs its own patterns before NER |
| General-purpose LLM extraction | Various | Many | Unreliable offsets, invented text, and too slow on CPU; the runtime has a separate LLM stage for what it does well |
| Hosted GLiNER2 ([Pioneer](../../crates/adapter/elide-pioneer-gliner)) | Service terms | Same family | Request text leaves the deployment; an adapter for operators who accept that |

### Why GLiNER2's privacy model

[GLiNER2](https://github.com/fastino-ai/GLiNER2) takes the extraction
schema with each call and returns character spans into the input. The
privacy fine-tune adds training on personal-data types across seven
languages. Its [technical report](https://arxiv.org/abs/2605.09973)
gives it the best span-level F1 (0.477) on the SPY benchmark of the
four systems compared, including the GLiNER v1, OpenAI, and NVIDIA
models above; that comparison is the authors' own and has not been
reproduced here. At 205M parameters it fits the CPU budget with room
for batching.

### Known gaps

- **Seven languages, fewer than OCR reads.** OCR also reads Polish,
  Czech, Danish, Norwegian, and Finnish, which this model was not
  trained on. Zero-shot extraction may still find some entities; that
  is untested.
- **Other languages fail silently.** The encoder (`mdeberta-v3-base`)
  saw about 100 languages, but the fine-tune did not, and a language
  outside the seven returns a successful, empty response. On one
  Chinese sentence holding a name, phone number, email, address,
  organization, and date, the English translation yields all six at
  0.92 to 1.0, and the Chinese yields nothing. Part of the cause is
  word splitting: GLiNER2 treats each non-ASCII character as a word,
  and a span covers at most eight. The runtime's patterns still catch
  formatted values such as phone numbers and emails, but not names or
  addresses.
- **Synthetic training data.** 4,910 generated texts, and an F1 of
  0.477 leaves many spans missed or wrong. The runtime's deterministic
  patterns run first for anything with a checkable format.
- **Weights not pinned.** `ELIDE_BENTO_NER_MODEL` names a Hub
  repository, loaded at its latest commit, so a warmer run after the
  publisher pushes serves the new weights. OCR's `owner/repo@<sha>` form
  is the one to follow.
- **512 encoder tokens per input.** Longer text is rejected rather than
  truncated, so a caller splits documents.
- **No evaluation on this project's data**, unlike OCR.

### When to revisit

- A GLiNER2 privacy model covering the Slavic and Nordic languages OCR
  reads, or a deployment that needs them.
- A local evaluation, on a deployment's own documents, showing a
  candidate ahead on the sensitive types.
- A GPU deployment, which makes larger encoders affordable.

## How it runs

The model is loaded once at startup; requests choose labels, not
weights. Only entity extraction is exposed: GLiNER2's classification
and structured extraction are outside the contract. The
[backend](src/elide_ner/inference/backends/gliner2.py) translates
descriptions and thresholds into the library's schema and calls
`batch_extract`.

**Batching.** BentoML combines concurrent callers into a window of up
to 32 items, with 15 seconds of queue latency and a 60-second request
timeout. The [pipeline](src/elide_ner/inference/pipeline.py) groups the
window by schema and threshold, runs each group as one extraction, and
restores request order, so different schemas share dispatch capacity
without sharing a model call. A larger window raises peak memory as
well as throughput.

**Input budgets.** Cost grows with both text and schema, so both are
bounded:

- Text is limited to 512 encoder tokens by default. Short strings skip
  the check; longer ones are scanned for a dense-character bound, and
  candidates past it are tokenized for the precise count, which the
  response reports.
- The schema is limited to 32 KiB of serialized JSON, labels and
  descriptions alike, so one large description cannot go unbounded.

Schema size is checked per caller before batching. Token counts are
checked inside the dispatched pipeline, so an overlong text fails the
batch it was dispatched with, as does an inference failure; checking
tokens per caller before dispatch would isolate them.

**Scope.** The service returns independent spans. It does not decide
that two spans are one entity, and format validation and policy remain
the runtime's. A new model or tokenizer needs the character-to-token
bound checked again, and raising the token limit does not raise the
encoder's capacity.

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `ELIDE_BENTO_NER_MODEL` | `fastino/gliner2-privacy-filter-PII-multi` | GLiNER2 model id or local path |
| `ELIDE_BENTO_NER_MAX_TOKENS` | `512` | reject longer inputs (the encoder's limit) |
| `ELIDE_BENTO_NER_MAX_SCHEMA_BYTES` | `32768` | reject larger serialized schemas |
| `ELIDE_BENTO_NER_BACKEND` | `gliner2` | the backend implementation |
| `ELIDE_BENTO_NER_QUANTIZE` | `false` | load fp16, roughly halving memory |
| `ELIDE_BENTO_NER_COMPILE` | `false` | `torch.compile` the model |
| `LOG_LEVEL` | `INFO` | logging level |

The service requests 2 CPUs and 4 GiB. FP32 weights alone measured about
1.92 GiB resident, and a batch of 16 with a twelve-label schema peaked
at about 2.35 GiB; the rest is headroom for larger batches and longer
inputs. Validate peak memory at the target batch size, text length,
and schema before lowering it.

The model licence is the operator's responsibility: the default is
Apache-2.0, and a model set in `ELIDE_BENTO_NER_MODEL` is the operator's
to check.

The image carries no weights. Starting with an empty cache while the
Hub is offline is a configuration error, and the service fails startup
rather than serving; see [`docker/`](../../docker).

## Run locally

```bash
make sync          # once: the tooling, plus each service's own .venv
make serve-ner
```

Or, from the repository root, after `make requirements`:

```bash
uv run --project packages/elide-ner bentoml serve elide_ner.service:NerService --reload
```

The model downloads into the local Hugging Face cache on first start.
`HF_HUB_OFFLINE=1` is declared on the service, so it applies to the
built image and not to `bentoml serve`, which is why this works with an
empty cache and the container does not.

## Tests

The default suite fakes the model, so it downloads nothing. The
`real`-marked tests run the real GLiNER2 model end to end; CI's
`real-models` job runs them when this service or `elide-core` changes:

```bash
uv run --project packages/elide-ner pytest packages/elide-ner -m real
```

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

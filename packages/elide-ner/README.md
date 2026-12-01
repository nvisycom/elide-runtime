# elide-ner

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Self-hosted, schema-driven NER/PII inference service for nvisy, backed by
[GLiNER2](https://github.com/fastino-ai/GLiNER2) behind an HTTP/JSON endpoint,
published as `ghcr.io/nvisycom/elide-ner`.

## Overview

`NerService` exposes a single `POST /recognize` endpoint. Each request carries a
**schema** describing the entity types to extract from the text:

- **entities** — zero-shot spans for the labels you ask for (`person`, `email`,
  `iban`, …), optionally steered with a description;

The response returns entity spans with Unicode character offsets and confidence
scores. Python owns the [versioned wire contract](../../contracts/ner/v1); the Rust
adapter converts character offsets to UTF-8 byte ranges. Request/response types come from [`elide_core.ner.v1`](../elide-core);
the generated contract lives at
[`elide_core.ner.v1`](../elide-core/src/elide_core/ner/v1).

Labels are **model-native** — the service returns exactly what the model emits
and does not map onto a shared taxonomy; that mapping is the consumer's job (the
nvisy runtime owns it).

BentoML batches concurrent calls, so the HTTP body wraps the list:

```json
{"requests": [
  {"text": "Ada Lovelace, ada@example.com",
   "schema": {"entities": [{"label": "person"}, {"label": "email"}]},
   "threshold": 0.5}
]}
```

The response is a JSON array of `NerResponse`. Within a batch, requests sharing
an identical schema run as one batched extraction.

### Self-hosted and offline by design

A single GLiNER2 model serves the deployment. The image carries no weights: a
cache is warmed before the service starts (see
[`docker/`](../../docker/README.md)), and the service then runs with the Hugging
Face Hub **offline** (`HF_HUB_OFFLINE=1`), resolving the model from that cache
so text never leaves the operator's network at request time. Starting with an
empty cache and the Hub offline is a configuration error, and the service fails
its startup rather than serving. The service logs
request ids and counts only — never input text or extracted spans. Inputs over
the model's token limit are **rejected** (not silently truncated), so PII past
the limit is never missed.

## Configuration

- `ELIDE_BENTO_NER_MODEL` — the GLiNER2 model id (or local path). Defaults to
  `fastino/gliner2-privacy-filter-PII-multi` (Apache-2.0, SOTA PII span-F1).
- `ELIDE_BENTO_NER_MAX_TOKENS` — reject inputs longer than this (default `512`, the
  model's encoder limit).
- `ELIDE_BENTO_NER_QUANTIZE` — load fp16 (`true`/`false`), roughly halving memory.
- `ELIDE_BENTO_NER_COMPILE` — `torch.compile` the model.
- `LOG_LEVEL` — logging level (default `INFO`).

> **Model licenses are the operator's responsibility.** The default is
> Apache-2.0; an operator-supplied `ELIDE_BENTO_NER_MODEL` is on the operator.

> **Resources.** The service defaults to `cpu: 2`, `memory: 4Gi`, and
> `max_batch_size: 32`. F32 weights alone were measured at ~1.92 GiB resident;
> peak memory reached ~2.35 GiB for a batch of 16 with a twelve-label schema.
> The 4 GiB allocation leaves headroom for extraction activations, larger
> batches, and longer inputs. Quantization can reduce weight memory; validate
> peak memory with the target batch size, text lengths, and schemas before
> reducing the allocation.

The default test suite fakes the model (no weight downloads in CI). A separate
set of `real`-marked tests exercises the engine against the real GLiNER2 model
end to end. They are excluded by default; CI's `real-models` job runs them when
this service or `elide-core` changes:

```bash
uv run --project packages/elide-ner pytest packages/elide-ner -m real   # downloads the GLiNER2 model
```

## Run locally

```bash
make sync          # once: the tooling, plus each service's own .venv
make serve-ner
```

or without make, from the repository root (the service resolves its exported
requirements against the working directory, so `make requirements` first):

```bash
uv run --project packages/elide-ner bentoml serve elide_ner.service:NerService --reload
```

The model is downloaded on first start, into the local Hugging Face cache.
The `HF_HUB_OFFLINE=1` described above is declared on the *service* — it
applies to the built image, not to `bentoml serve` on a developer machine,
which is why this works with an empty cache and the container does not.

To run the published image instead, with its cache warmed by a one-shot init
container, see [`docker/`](../../docker/README.md).

## Versioning

The Python models in [`elide-core`](../elide-core) own the versioned HTTP
contract. JSON Schema, shared fixtures, and Rust wire types are generated
together; see [NER v1](../../contracts/ner/v1). The Rust adapter owns conversion
into its domain types, including Unicode character offsets to UTF-8 byte ranges.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Changelog

See [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history.

## License

Apache 2.0 License, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

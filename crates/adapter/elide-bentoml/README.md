# elide-bentoml

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

The client for this repository's inference services: NER, OCR, and speech-to-text over one HTTP contract.

## Overview

Each backend implements the trait elide defines for its modality
(`elide-ner`, `elide-image::ocr`, `elide-audio::stt`) behind a feature
apiece (`ner`, `ocr`, `stt`), over a shared HTTP client, parameter
validation, and error translation. The services it speaks to live
under [`packages/`](../../../packages).

It speaks the wire contract, not BentoML or the model behind it, so
any service reproducing the contract is a drop-in replacement; see
[`elide-core`](../../../packages/elide-core). The wire types are
generated from the Python models and committed; the conversions into
elide's domain types are written by hand, since they carry what a
schema cannot (character offsets to byte ranges, a page hierarchy to
flat regions, milliseconds to time spans).

## End-to-end tests

The adapters can be tested over real HTTP against the production Python
services, with only the model libraries replaced by deterministic
fakes. Request validation, adaptive dispatch, image and audio decoding,
backend projection, and the Rust domain conversion all run as they do
in production, with no weights and no GPU.

```sh
cargo test --locked -p elide-bentoml --test ner --test ocr --test stt -- --ignored
```

They need a running Docker daemon. Testcontainers builds one test image
from the `e2e` dependency group of the root tooling project's lock and
starts an isolated container per service, managing ports, readiness,
logs, and cleanup. No local Python environment is needed.

The tests are opt-in because ordinary Rust tests do not require Docker;
the wire-contract workflow runs them in CI. They cover canonical and
localized NER labels and Unicode offsets, batch ordering, OCR
confidence filtering and pixel geometry, STT millisecond timings and
words, and the services' validation errors. They verify integration,
not model accuracy, which the services' own `real`-marked tests cover.

## Project

- **Changelog**: [CHANGELOG.md](../../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

# contracts

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

The generated snapshots of the inference services' wire contracts: JSON Schema, shared fixtures, and Rust wire types.

## Overview

The Pydantic models in
[`elide-core`](../packages/elide-core) define the NER, OCR, and STT
HTTP contracts. Generated from them and tracked here, per contract and
version:

- [NER v1](ner/v1): Unicode character offsets, converted to UTF-8 byte
  ranges.
- [OCR v1](ocr/v1): pixel geometry and polygons, a hierarchy flattened
  to regions.
- [STT v1](stt/v1): integer millisecond timings, optional speakers and
  words.

These are reviewable snapshots, not build output, and are committed
with the generated `wire.rs` files in
[`elide-bentoml`](../crates/adapter/elide-bentoml). Ordinary Rust builds
use the committed types and need no Python.

## Generating

Rust types are generated with [Typify](https://github.com/oxidecomputer/typify).
Install the pinned generator and the formatter once:

```sh
cargo install cargo-typify --version 0.5.0 --locked
rustup toolchain install nightly --component rustfmt
```

Then regenerate every schema, fixture, and wire type from the
repository root, or check that nothing has drifted, as CI does:

```sh
uv run python scripts/gen_contracts.py
uv run python scripts/gen_contracts.py --check
```

## Schemas and types

Python exports canonical JSON Schema 2020-12. A small conversion renames
definition and tuple keywords for Typify's Draft 7 reader, leaving the
tracked schemas unchanged. Typify owns the Rust types, including string
enums, non-empty strings, positive integers, and fixed-size geometry
tuples.

What a schema cannot say stays in the handwritten adapters: domain
conversions and cross-field checks, such as Unicode offsets and timing
order. CI runs the Python and Rust tests against the same fixtures. An
additive optional field can stay in its version; a breaking change
needs a new one.

## Project

- **Changelog**: [CHANGELOG.md](../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

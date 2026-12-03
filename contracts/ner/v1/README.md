# NER v1

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

The NER contract: entity spans with Unicode code-point offsets.

## Overview

The Pydantic models in
[`elide_core.ner.v1`](../../../packages/elide-core/src/elide_core/ner/v1)
own this contract; `contract.py` adds the BentoML request object and the
response array. Generated from them: the request and response JSON
Schemas, the shared fixtures, and the Rust wire types in
[`elide-bentoml`](../../../crates/adapter/elide-bentoml/src/ner/wire.rs).
See [`contracts/`](../..) to regenerate.

## Offsets

Offsets are Unicode code-point indices into the original text, start
inclusive and end exclusive, with no normalization. The Rust adapter
converts them to UTF-8 byte ranges, checking bounds and the matched
text. The fixtures cover ASCII, accented text, characters outside the
Basic Multilingual Plane, CJK, and combining characters.

## Labels

The Rust adapter requires explicit labels, since the service has no
fixed label set: missing labels fail locally, and an explicitly empty
list returns an empty result without a request.

## Beyond the schema

Response metadata stays in the wire types even where elide's response
has no field for it. Optional fields may be omitted or null.
Cross-field validation and the model's input budget need behavioural
tests; a schema cannot enforce them.

## Project

- **Changelog**: [CHANGELOG.md](../../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

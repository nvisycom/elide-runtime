# STT v1

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

The speech-to-text contract: segments and words with millisecond timings.

## Overview

The Pydantic models in
[`elide_core.stt.v1`](../../../packages/elide-core/src/elide_core/stt/v1.py)
own this contract. `SttInput` is `{"request": {...}}`, and `SttOutput` is
the response object itself. See [`contracts/`](../..) to regenerate.

## Timings

Every timestamp and duration is a whole number of milliseconds. The Rust
adapter converts segment and word timings to elide's time spans,
keeping text, speaker labels, language, and confidence where present.
It rejects inverted timings and values too large for elide's
microseconds. Zero-length spans are valid, as they are in Python.

## Beyond the schema

The wire types keep model metadata, the overall language, and the
duration, which elide's response has no field for. Optional hints and
metadata may be omitted or null. The fixtures cover speakers, word
timings, optional fields, zero-length spans, and an empty transcript.

## Project

- **Changelog**: [CHANGELOG.md](../../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

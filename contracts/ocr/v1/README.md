# OCR v1

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

The OCR contract: a page hierarchy with pixel geometry.

## Overview

The Pydantic models in
[`elide_core.ocr.v1`](../../../packages/elide-core/src/elide_core/ocr/v1.py)
own this contract. `OcrInput` is `{"requests": [...]}`, and `OcrOutput`
is a response array in request order. See [`contracts/`](../..) to
regenerate.

## Geometry

Boxes are image pixels from a top-left origin. Polygons have exactly
four `[x, y]` points. Pages are numbered from one.

The Rust adapter keeps text and page numbers while flattening pages,
blocks, lines, and words into regions: words where available, then
lines, then blocks. Boxes become minimum and maximum corners without
normalization. A page number too large for elide's `u32` is rejected
rather than truncated.

## Beyond the schema

The wire types keep polygons, block kinds, page dimensions, and model
metadata, which elide's conversion leaves out today. The fixtures cover
rotated geometry, word confidence, both fallback levels, and an empty
result. Field limits stay enforced by the Python service.

## Project

- **Changelog**: [CHANGELOG.md](../../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

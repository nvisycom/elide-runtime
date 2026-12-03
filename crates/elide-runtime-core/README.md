# elide-runtime-core

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

The primitives every Elide Runtime crate shares.

## Overview

A small crate below the rest, depending on elide alone. It holds what
every runtime crate speaks but none of them owns:

- **`DocumentContext`**: what a caller asserts about a document
  (languages, jurisdictions, purpose, audience, tags), carried from
  analyze through anonymize.
- **`Sha256`**: the digest a file is known by outside the engine, which
  anyone can recompute with standard tools.
- **`Salt`**: 32 random bytes that seal a digest, so a recipient of the
  redacted file cannot confirm a guess at a withheld value against the
  original's digest.
- **The modality walk**: one traversal over every modality the runtime
  handles, so adding a modality is one change.

## Scope

It stays narrow on purpose. Governance belongs to
`elide-runtime-governance`, deployment configuration to
`elide-runtime-deployment`, and the engine to `elide-runtime`. A type
joins this crate only when several of those need it and it fits none
of them.

## Features

- `testing`: the assertions the runtime crates' tests share, for
  extracting and checking an error from a result whose value cannot be
  printed. Enable it in `dev-dependencies` only, so no production build
  includes it.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

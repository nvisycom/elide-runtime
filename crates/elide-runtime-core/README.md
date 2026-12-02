# elide-runtime-core

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

The primitives every Elide Runtime crate shares.

## Overview

A small crate below the rest, depending on elide alone. It holds what
the runtime's crates all speak but that belongs to none of them in
particular: what a caller asserts about a document, from analyze
through anonymize; the SHA-256 digest a file is identified by
outside the engine, which anyone can recompute with standard tools;
and the one walk over every modality the runtime handles, so adding
a modality is one change.

With the testing feature, it also carries the assertions the runtime
crates' tests share, for extracting and checking an error from a
result whose value cannot be printed. A crate enables it in its
dev-dependencies only, so no production build includes them.

It stays narrow on purpose. Governance belongs to elide-runtime-governance,
deployment configuration to elide-runtime-deployment, and the engine to
elide-runtime; a type joins this crate only when several of those
need it and it fits none of them.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Changelog

See [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history.

# elide-runtime

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

The stateless redaction engine over elide: analyze a document, review what it found, anonymize it.

## Overview

The engine bundles elide's codec, detection, recognition, redaction, and
orchestration layers into one pipeline per request. A host builds a
`Provider` from a `Deployment`, wraps it with `Engine::new`, and drives
documents through two verbs:

- `analyze` reads a document and returns an `AnalyzedDocument`: a
  `PendingReport` of what was found, with each detection's trail, which
  the host holds and has reviewed however it sees fit, and the
  enrichment beside it.
- `anonymize` applies that pending report and returns the redacted file with a
  `Certificate` of what it withheld, from which file, under which
  policies.

Every call is self-contained: no persistence, no HTTP layer, no
background tasks. A host (a SaaS backend, a desktop app, a CLI, an SDK)
owns its own workflow and storage on top.

## The pending report

A `PendingReport` is elide's report, amended by review, beside what anonymize
needs that elide does not model: the file it was read from, by digest,
and the request context anonymize runs under again. It holds
references and decisions, not the document's content. A host persists
it however it likes, keeps its digest where the pending report's carrier cannot
change it, and reads it back against that digest.

A pending report is the issuer's alone. It holds the original file's plain
digest and the salt that seals the certificate's, and either lets
whoever holds the redacted file test a guess at a withheld value. Keep
it as private as the original document, and out of logs.

## One dependency

This crate is the umbrella entry point. It re-exports the deployment,
provider, governance, review, template, and certificate vocabulary, and
elide itself, whole, as `elide`, at the version the engine was built
with, so a host names elide's types through it and they always match.
A host depends on this crate alone.

Building orchestrators from configuration belongs to
`elide-runtime-provider`; the engine holds one and knows nothing about
where its configuration came from.

## Features

- **Codecs.** `all-modalities`, on by default, turns on every codec
  through `tabular`, `image`, `audio`, and `document`, each also
  available alone as `codec-*`. `codec-mp3` (patent licensing),
  `codec-pdf-render` (a native renderer), and `codec-sniff` (detecting
  an undeclared format) stay opt-in.
- **Export.** `export-csv` writes a pending report or an anonymized
  document as flat tables that join on an entity id; `export-zip`
  bundles those tables into one archive. JSON needs no feature: both
  are `Serialize`.
- **Certificates.** `certificate-pdf` renders a certificate as a
  PDF/A-2b document; `certificate-noto` adds Noto Sans, so names in
  non-Latin scripts print legibly.
- **Hosted backends.** `deepgram`, `pioneer`, and `google-document-ai`
  each enable a third-party backend. All are off by default, because
  each sends document content outside the deployment.
- **Testing.** `mocks` enables the `mock` backend kind in every lineup,
  so tests run without a model. Never enable it in production.
  `test-util` exposes elide's ready-made documents as
  `elide::test_util`, for a host's own tests.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

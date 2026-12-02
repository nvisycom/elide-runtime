# elide-runtime

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Stateless multimodal redaction engine over elide.

## Overview

The engine bundles Elide's codec, detection, recognition, redaction,
and orchestration layers into a single per-request pipeline. A caller
builds a Provider from a Deployment, wraps it with Engine::new,
then drives documents through analyze and anonymize. Every call is
self-contained: no persistence, no HTTP layer, no long-running
background tasks. Hosts (a SaaS backend, a Tauri app, a CLI, an SDK)
own their own workflow and storage on top.

Owns the two verbs and the document model between them: analyze
returns an audit a host holds and edits however it sees fit, and
anonymize applies it, returning the redacted file with a certificate
of what it withheld, from which file, under which policies. Building
the orchestrators those verbs run on belongs to elide-runtime-provider, which
turns a deployment's configuration into Elide runtime values; this
crate holds an Engine over one and knows nothing about where that
configuration came from.

This crate is the umbrella entry point: everything a caller needs is
surfaced here, including the deployment and provider vocabulary, the
document a call takes, the governance vocabulary, review, templates,
and certificates. The Elide toolkit is
re-exported whole as `elide`, at the version the runtime was built
with, rather than mirrored type by type, so a host names elide's own
types through it and they always match the engine's. A host depends on this crate alone, and on elide-runtime-certificate
as well only to render certificates as PDFs.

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

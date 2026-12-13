# elide-runtime-provider

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Turns a deployment's configuration into the elide values a request runs on.

## Overview

A `Deployment` decides some things once: which NER model, which LLM
provider, which OCR and STT engines. Building it yields a `Provider`.

A `Provider` then builds an orchestrator per request, because an
orchestrator carries what no deployment-wide value could hold: the
policies in force, the caller's selection and key, and a correlation
id. Configuration is parsed once; an orchestrator is built per request,
from a `RequestContext`.

This crate depends on elide, the governance vocabulary, and the
deployment configuration, never on the engine. It turns configuration
into elide runtime values and knows nothing about documents, pending
reports, or reviews. A host loads a `Deployment` from a file, an environment
variable, or an encrypted row in its own database, and builds; neither
crate learns which.

## Credentials and keys

Backend credentials travel inside the backend configuration, because
that is where elide's provider types keep them: an LLM recognizer
names its model and its API key together. A serialized deployment
therefore holds credentials, and belongs wherever the deployment
already keeps secrets.

Cryptographic keys are not in the deployment at all. A key belongs to
the caller asking for redaction, not to the process serving them, so it
travels on the `RequestContext` with the request that needs it. One
provider then serves many callers, each with its own key.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

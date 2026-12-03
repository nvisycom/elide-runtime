# elide-runtime-deployment

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

What a deployment decides once, before any request arrives.

## Overview

A `Deployment` is the whole of an operator's configuration: which
backends exist and how to reach them, which of them a caller may
select, and how language detection is narrowed. A host loads one at
startup and hands it to `elide-runtime-provider`, which builds the
backends it names.

It is deliberately not request schema. Everything here belongs to
whoever operates the deployment: it holds API keys and base URLs, and
a request never sends any of it. What a request may say lives in
`elide-runtime-governance` (the policies and their vocabulary) and in
`elide-runtime-provider`'s `RequestContext`. Keeping the two apart lets
the request surface stay safe to serialize and log, while the
deployment surface is treated as a secret.

## Loading

A deployment is read from a TOML file, from a document already in hand,
or built in code. All three produce the same value and run the same
checks.

Secrets are named rather than held: a `${VAR}` reference in a string
value is expanded from the process environment at load, so the file
can live wherever the configuration does. The file is parsed before
anything is expanded, so a variable fills only the string it sits in
and cannot add or override configuration, whatever it holds. A
reference that cannot be resolved fails the load rather than becoming
an empty string, which would reach the backend as a credential and
surface as an authentication error far from its cause.

## Validated by construction

A `Deployment` that exists is one the runtime can build. Its fields are
read-only and every way in validates, so a configuration that parses
but cannot run never survives as a value. Two things are refused:

- a rate limit that would never admit a call, since the decorators it
  configures reject a zero rate;
- two components in one lineup sharing a name, since a request selects
  components by name, so the duplicate would be unreachable and every
  detection from either would carry the same attribution.

Deserializing through serde directly runs the same checks. The TOML
loaders report a failed check as invalid rather than malformed;
deserializing directly reports it through the deserializer's own
error, with the same message.

## What's covered

Four component lineups, each selected per request by name or by tag:

- **NER**: BentoML-hosted models, and Pioneer's hosted GLiNER2.
- **LLM**: OpenAI, Anthropic, Gemini, and Ollama, each attached to the
  modalities its configuration names.
- **OCR**: BentoML-hosted models, and Google Cloud Document AI.
- **STT**: BentoML-hosted models, and Deepgram.

Beside the lineups: an availability restriction the operator sets and a
request cannot widen, a rate and concurrency limit per component, and
the language candidates detection may return.

## Features

Each hosted third-party backend sits behind its own feature, off by
default: `pioneer`, `google-document-ai`, and `deepgram`. Each sends
document content outside the deployment's own infrastructure, and a
build without the feature cannot name the backend, so configuration
alone can never route documents to a service the build was not meant
to reach. `mocks` enables the test-only `mock` backend kind.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

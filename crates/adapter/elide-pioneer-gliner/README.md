# elide-pioneer-gliner

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

A NER backend over Pioneer's hosted GLiNER2, the same model family the self-hosted elide-ner service runs.

## Overview

A `Backend` over [Pioneer](https://pioneer.ai)'s hosted GLiNER2 API.
The self-hosted [`elide-ner`](../../../packages/elide-ner) service runs
the same model family, so the two are directly comparable. It is a
sibling to [`elide-bentoml`](../elide-bentoml), not part of it: both
implement the same trait, so a deployment picks one without either
knowing about the other.

Pioneer publishes no Rust SDK, so this speaks to `POST /gliner-2`
directly over `reqwest`: one request, `X-API-Key` for authentication,
and a JSON body carrying the text, the labels to extract, and a
confidence threshold. `include_confidence` and `include_spans` are
always set, since without them the response carries neither a score
nor an offset, which are what a `NerSpan` is made of.

## Choices

**Zero-shot labels.** Labels arrive per call, so any label the caller
names is extracted. elide's `Label` can carry a description to steer a
zero-shot model, but Pioneer's schema is a list of bare names, so
descriptions are dropped.

**Offsets are converted, not copied.** Pioneer reports character
positions, and `NerSpan::offset` is a byte range. The two coincide only
for ASCII, so a document with an accented name would otherwise shift
every following span onto the wrong bytes. A span that does not
resolve against the submitted text, or whose length disagrees with the
text Pioneer echoes back, is dropped rather than repaired.

**Zero retention on request.** `with_zero_retention()` sends
`store: false` on every request. It is off by default, so a deployment
gets Pioneer's own behaviour unless it opts in, and it is a request
rather than a guarantee; see below.

## Before production

**This sends the text to be scanned to a third party**, which for a
redaction pipeline is the unredacted original. `elide-ner` runs the
same open-weight model (`fastino/gliner2-privacy-filter-PII-multi`,
Apache-2.0) with no egress, so this backend buys convenience rather
than capability.

Pioneer's published terms make that a live concern. From their Trust &
Safety documentation, as of September 2026:

| | Their wording |
|---|---|
| Retention | "API inputs and outputs are retained indefinitely" by default, tiering "to colder storage over time but ... not automatically deleted". Per-request `store: false` gives "full zero-retention handling", but only "for eligible use cases", which are not listed. |
| Platform training | "Sometimes, by default. Unless you opt out, we may use inputs and outputs you send through the API to improve and train our models." The opt-out is an Enterprise setting. |
| Task-model training | Separate, and not covered by that opt-out: inference data "is used for continuous adaptation and remediation training of your own task models ... regardless of the platform-training opt-out". |
| DPA | "At this time, we do not offer a Data Processing Addendum (DPA)." |
| SOC 2, ISO 27001 | Both in progress; a report is expected around November 2026. |
| HIPAA | No BAA documented at any tier. |
| Sub-processors | 15, all in the US, listed July 2026. They include OpenAI and Anthropic for AI services; whether GLiNER2 calls stay off that path is not documented. |

Two controls exist, so this is a configuration decision rather than a
flat no: `store: false` per request, where the use case is eligible,
and the Enterprise platform-training opt-out. Neither reaches the
task-model training, which their own page says continues regardless,
so on the published terms there is no documented way to stop submitted
text from training anything at all. For a de-identification product,
take that decision deliberately.

An enterprise VPC deployment is mentioned in their materials but is
sales-gated and undocumented. Since the weights are already Apache-2.0
on Hugging Face, that is the variant worth asking about: it would make
this backend an alternative rather than a trade.

Confirm the terms with Pioneer rather than from this table, which will
age.

## Known API quirks

- The `gliner2` Python client still hardcodes `https://api.fastino.ai`,
  whose TLS certificate expired in October 2025. The live endpoint is
  `https://api.pioneer.ai`, which this crate defaults to.
- Pioneer's docs show GLiNER2 through an OpenAI-compatible
  `/v1/chat/completions` route with `model: "fastino/gliner2-large-v1"`,
  but that model is missing from a live `GET /v1/models`. This crate
  uses the dedicated `/gliner-2` route, which their own Python client
  calls and their OpenAPI spec types.

## Project

- **Changelog**: [CHANGELOG.md](../../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

# elide-aws-textract

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

An OCR backend over AWS Textract, the hosted alternative to the self-hosted elide-ocr service.

## Overview

A `Backend` over [Textract](https://aws.amazon.com/textract)'s
`DetectDocumentText`. It is a sibling to
[`elide-bentoml`](../elide-bentoml), not part of it: both implement the
same trait, so a deployment picks one without either knowing about the
other. The self-hosted alternative is
[`elide-ocr`](../../../packages/elide-ocr); the other hosted one is
[`elide-google-document-ai`](../elide-google-document-ai).

Transport is the official
[`aws-sdk-textract`](https://crates.io/crates/aws-sdk-textract) crate,
re-exported as `elide_aws_textract::textract`, so configuring a client
needs no second dependency. `TextractOcr::new` takes that client, which
carries the region, credentials, and retry policy.

## Choices

**`DetectDocumentText`, not `AnalyzeDocument`.** This backend wants text
and geometry. The analysis features (forms, tables, queries) cost more
per page for results elide's layout has nowhere to put. The synchronous
call matches the `Backend` contract's single `await`; the asynchronous
`StartDocumentTextDetection` is a job queue whose results land in S3.

**Words, not lines.** Regions are emitted at `WORD` level, and `LINE`
and `PAGE` blocks are discarded: elide's `Layout` is a flat list, and
words are where redaction wants its spans.

**Geometry is denormalized.** Textract reports boxes as ratios of the
page and never sees its pixel size, so they are scaled against the
`dimensions` on the request; a wrong size would redact the wrong
region. A box that is not finite, is negative, or leaves the unit
square is dropped rather than clamped.

**Confidence is rescaled.** Textract reports `0.0..=100.0`, divided by
100 before it reaches elide, whose `Confidence` clamps rather than
rescales: an undivided 99.2 would saturate to 1.0.

## Before production

**This sends document images to a third party**, which for a redaction
pipeline is the unredacted original. `elide-ocr` runs locally with no
egress.

Textract's default data posture is the weakest of the hosted OCR
providers, which is why it is the second hosted backend, not the first.
Out of the box, AWS may use content Textract processes to improve its
services, including training models, and may store it outside the
region the request was made in.

Both are opt-out, through an **AWS Organizations AI services opt-out
policy**: not a per-request flag, and not a setting on the account
calling the API. It attaches at the organization root, an
organizational unit, or an account, and the effective policy is what
those combine to. Set it before the first production page, and verify
the effective policy for the account making these calls.

Textract is HIPAA-eligible under the AWS BAA, and supports VPC
endpoints (AWS PrivateLink) to keep requests off the public internet.
Neither is on by default.

This section was written in September 2026. Confirm the terms with AWS
rather than from it.

## Project

- **Changelog**: [CHANGELOG.md](../../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

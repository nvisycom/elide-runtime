# elide-google-document-ai

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

An OCR backend over Google Cloud Document AI, the hosted alternative to reach for first.

## Overview

A `Backend` over [Document AI](https://cloud.google.com/document-ai)'s
Enterprise Document OCR processor. It is a sibling to
[`elide-bentoml`](../elide-bentoml), not part of it: both implement the
same trait, so a deployment picks one without either knowing about the
other. The self-hosted alternative is
[`elide-ocr`](../../../packages/elide-ocr).

Transport is Google's official
[`google-cloud-documentai-v1`](https://crates.io/crates/google-cloud-documentai-v1)
crate, re-exported as `elide_google_document_ai::document_ai`, so
configuring a client needs no second dependency. `DocumentAiOcr::new`
takes the client and the full processor name,
`projects/{p}/locations/{l}/processors/{id}`.

## Choices

**Online, not batch.** `process_document` returns the document from one
call, matching the `Backend` contract's single `await`. Google
documents the online path as processed in memory and not persisted to
disk, which `batch_process_documents` does not promise.

**Tokens, not lines.** Regions are emitted at token level, Document
AI's word and the finest granularity it reports. Blocks, paragraphs,
and lines are discarded: elide's `Layout` is a flat list, and words are
where redaction wants its spans.

**Pixel geometry.** Boxes come from the response's pixel `vertices`
rather than its `normalized_vertices`, so no page size is needed. A
layout without pixel vertices is dropped rather than placed at the
origin, which would redact the wrong part of the image. Confidence
already arrives in `0.0..=1.0`.

**Byte offsets, checked.** Text is carried once on the document and
addressed by byte offset, so each span is sliced out of it. An anchor
that runs past the text, is inverted, or lands inside a multi-byte
character is skipped rather than clamped: a mis-sliced span redacts the
wrong bytes.

## Before production

**This sends document images to a third party**, which for a redaction
pipeline is the unredacted original. `elide-ocr` runs locally with no
egress.

Google's terms are the best documented of the hosted OCR providers, and
the reason this is the one to reach for first where either fits
([`elide-aws-textract`](../elide-aws-textract) is the other):

- online processing is "processed in memory ... not persisted to disk";
- "we never use customer data to train our Document AI models";
- Document AI is covered by the HIPAA BAA.

Two settings still need choosing deliberately:

- **Use the online path.** `batch_process_documents` writes to Cloud
  Storage and carries none of the in-memory guarantee.
- **Set a regional endpoint.** The global default gives no
  data-residency guarantee.

This section was written in September 2026. Confirm the terms with
Google rather than from it.

## Project

- **Changelog**: [CHANGELOG.md](../../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

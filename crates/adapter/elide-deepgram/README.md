# elide-deepgram

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

A speech-to-text backend over Deepgram, the hosted alternative to the self-hosted elide-stt service.

## Overview

A `Backend` over [Deepgram](https://deepgram.com)'s hosted
transcription API, with optional speaker diarization. It is a sibling
to [`elide-bentoml`](../elide-bentoml), not part of it: Deepgram has no
BentoML service in front of it, and both implement the same trait, so
a deployment picks one without either knowing about the other. The
self-hosted alternative is [`elide-stt`](../../../packages/elide-stt).

Transport is the official [`deepgram`](https://crates.io/crates/deepgram)
crate, re-exported as `elide_deepgram::deepgram`. Pass a configured
`deepgram::Deepgram` to `from_client` for a regional or self-hosted
endpoint, with no second dependency.

## Choices

**Pre-recorded, synchronous.** One call returns the transcript,
matching the `Backend` contract's single `await`.

**Utterances, always.** The request asks for `utterances`, which turn
Deepgram's flat per-channel transcript into the segments elide models.
A response without them is a protocol error, not an empty transcript.

**Whole milliseconds.** Timings arrive as float seconds and are rounded
to milliseconds, so adjacent spans do not gap. Speaker indices become
`SPEAKER_00`-style labels, matching the self-hosted service.

**No provider redaction.** Deepgram's own `redact` option is not
exposed. Redaction is elide's job, and a provider-redacted transcript
would no longer match the audio whose offsets elide needs.

## Before production

**This sends raw audio to a third party.** In a redaction pipeline that
is unredacted audio: personal data, and biometric data under GDPR
Article 4(14) where it is processed to identify a speaker, leaving the
deployment before anything is redacted. The self-hosted `elide-stt`
service exists so that does not have to happen.

Deepgram offers a BAA on request, an `mip_opt_out` parameter to keep
submitted audio out of model training, and an EU endpoint. Which of
those apply depends on the contract tier, so settle them in writing
before this backend carries production audio.

## Project

- **Changelog**: [CHANGELOG.md](../../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

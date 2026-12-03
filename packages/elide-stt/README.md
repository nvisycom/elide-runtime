# elide-stt

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Self-hosted speech-to-text with word timings, wrapping faster-whisper, published as `ghcr.io/nvisycom/elide-stt`.

## Overview

`SttService` transcribes audio into text with time spans, so audio
reaches the same detection pipeline as text, and the runtime can
silence the stretch where a sensitive word was spoken. Transcription is
[faster-whisper](https://github.com/SYSTRAN/faster-whisper), with
optional [pyannote](https://github.com/pyannote/pyannote-audio)
diarization for speaker labels.

The service owns model execution and the
[`elide_core.stt.v1`](../elide-core/src/elide_core/stt/v1.py) contract,
and [any service speaking it](../elide-core#bringing-your-own-inference)
can replace this one.

## Endpoint

`POST /transcribe` takes one object under `request`, not a list: the
endpoint does not batch, since clip lengths vary so widely that
coalescing them would hold short requests behind a long one.

```jsonc
// request
{ "request": { "audio": "<base64>", "filename": "call.wav", "language": "en" } }

// response
{
  "segments": [
    { "start_ms": 0, "end_ms": 2400, "text": "Hello there.",
      "speaker_id": "SPEAKER_00", "language": "en", "confidence": 0.94,
      "words": [{ "start_ms": 0, "end_ms": 480, "text": "Hello", "confidence": 0.97 }] }
  ],
  "model_id": "large-v3-turbo", "language": "en", "duration_ms": 2400
}
```

Timings are whole milliseconds. faster-whisper works in float seconds;
projection rounds them once, clamps negatives to zero, and drops entries
with missing or inverted timings, keeping zero-length ones. Word
probability becomes confidence. The
[Rust adapter](../../crates/adapter/elide-bentoml/src/stt/response.rs)
converts the timings into elide's time spans.

The `language` hint is BCP-47, so a regional tag such as `en-US` is
ordinary input. Whisper accepts only its own bare codes, so the backend
passes the primary subtag; a language Whisper does not know is dropped,
and the clip is auto-detected. The `filename` is accepted but does not
select a decoder.

## Choosing the model

Beyond [what every model must meet](../elide-core#what-every-model-must-meet),
this service needs:

- **Per-word timings**, not only per-segment ones, since the runtime
  silences single words.
- **Many languages, detected rather than declared**: recordings arrive
  in whatever language was spoken, often without a hint.
- **Long clips on CPU**: up to an hour of audio within the 900-second
  timeout.
- **Optionally, who spoke when**, off by default since it needs a
  second model.

### Options considered

Transcription:

| Option | Licence | Languages | Verdict |
|---|---|---|---|
| **Whisper `large-v3-turbo`** on faster-whisper | MIT | 99 | **Chosen.** Native word timings, CPU-viable through CTranslate2 `int8` |
| Whisper `large-v3` on faster-whisper | Apache-2.0 | 99 | Slightly more accurate, but its 32-layer decoder (turbo has 4) makes it 2 to 5 times slower |
| WhisperX | BSD-2-Clause | 99 | The same Whisper plus a forced-alignment pass that native word timings make unnecessary; it also pins `huggingface-hub<1.0.0`, which would hold this service's Hub stack back |
| NVIDIA Parakeet-TDT-0.6B-v3 | CC-BY-4.0 | 25 European | Far faster on GPU, but needs NeMo and is GPU-oriented |
| NVIDIA Canary-Qwen-2.5B | CC-BY-4.0 | English | English only |
| Mistral Voxtral Small | Apache-2.0 | 8 | Needs vLLM and about 55 GB of GPU memory |
| Hosted ([Deepgram](../../crates/adapter/elide-deepgram)) | Service terms | Many | Audio leaves the deployment; an adapter for operators who accept that |

Diarization:

| Option | Licence | Verdict |
|---|---|---|
| **`pyannote/speaker-diarization-community-1`** | CC-BY-4.0, gated | **Chosen.** Supersedes 3.1 |
| `pyannote/speaker-diarization-3.1` | MIT, gated | The previous release |

### Why Whisper `large-v3-turbo`

It is not the accuracy leader: about ten open models score better on
the [Open ASR Leaderboard](https://huggingface.co/spaces/hf-audio/open_asr_leaderboard),
and each fails a requirement above, by needing a GPU serving stack,
covering fewer languages, or both. Turbo keeps Whisper's 99 languages
and language detection, reports word timings natively, and runs on CPU
through CTranslate2, for a small accuracy cost against `large-v3`.
Diarization is assembled beside it rather than through WhisperX, so
each stage has its own configuration and loading.

### Known gaps

- **Not the most accurate transcriber available**: a deliberate trade
  for CPU and language coverage.
- **Word timings are estimates.** Whisper derives them from attention,
  not acoustic alignment, so a word's edges can be off by a fraction of
  a second, and redacting audio may need a margin.
- **Speakers per segment, not per word.** A segment with two speakers
  goes to whichever speaks longer in it.
- **Diarization needs a gated download**, so it cannot be warmed
  anonymously.
- **No accuracy or speed measured on this project's audio.** The
  fixtures check the contract, not recognition quality.
- **Weights not pinned.** `large-v3-turbo` and the diarization model
  resolve to the latest commit of their Hub repositories when the warmer
  runs. The alias currently resolves to
  `dropbox-dash/faster-whisper-large-v3-turbo`; set that repo id
  directly to hold it fixed.

### When to revisit

- A GPU deployment: Parakeet becomes the strongest candidate for
  European languages, at the cost of carrying NeMo.
- Redaction needing tighter word edges than Whisper gives, which would
  bring back a forced-alignment stage.
- A local evaluation on a deployment's own recordings.

## How it runs

The transcription model loads once at startup. `ELIDE_BENTO_STT_MODEL`
is a faster-whisper size, a CTranslate2 repo id, or a local directory
of converted weights; a directory is loaded where it lies, and one
without a `model.bin` is refused when settings load.

**Bounded decoding.** The [pipeline](src/elide_stt/inference/pipeline.py)
applies two independent budgets, since byte size does not determine
duration. The payload budget, 512 MiB by default, is checked as a
base64 length before decoding. The duration budget, an hour by
default, is enforced while decoding to mono 16 kHz audio: it reads at
most the budget plus one second, so an overlong clip is caught without
decoding all of it. Invalid or empty audio and exceeded budgets return
`400`; inference failures return `500`. The service requests 4 CPUs.

**Diarization.** Off by default: it loads a second model, roughly
doubles latency, and the default pipeline is gated on Hugging Face. To
enable it, accept the terms on the model's page, then set
`ELIDE_BENTO_STT_DIARIZE=1` and `ELIDE_BENTO_STT_HF_TOKEN`. Each segment
takes the speaker with the greatest overlap. A `speaker_id` such as
`SPEAKER_00` groups segments within one transcript; it is not an
identity across calls. The default pipeline is CC-BY-4.0, unlike the
other defaults, so check it against a deployment's licence policy.

**Only point `ELIDE_BENTO_STT_DIARIZE_MODEL` at a repo you trust.**
pyannote loads its pipeline with `weights_only=False` and imports a
module named in the checkpoint, so loading a checkpoint runs its
author's code; `lightning` carries a matching advisory
([PYSEC-2026-3624](https://osv.dev/vulnerability/PYSEC-2026-3624)),
fixed upstream but unreleased as of 2.6.5. A request cannot reach it:
the checkpoint loads once at startup from a fixed repo, and the handler
sees only the caller's audio and language hint. Repointing the
variable at an untrusted repo is what would make it a code-execution
path.

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `ELIDE_BENTO_STT_MODEL` | `large-v3-turbo` | faster-whisper size, Hub repo id, or local weights directory |
| `ELIDE_BENTO_STT_DEVICE` | `cpu` | `cpu` or `cuda` |
| `ELIDE_BENTO_STT_COMPUTE_TYPE` | `int8` on CPU, `float16` on CUDA | faster-whisper precision |
| `ELIDE_BENTO_STT_WORD_TIMESTAMPS` | on | per-word timings |
| `ELIDE_BENTO_STT_DIARIZE` | off | pyannote speaker labels |
| `ELIDE_BENTO_STT_HF_TOKEN` | none | required when diarizing |
| `ELIDE_BENTO_STT_DIARIZE_MODEL` | `pyannote/speaker-diarization-community-1` | diarization pipeline |
| `ELIDE_BENTO_STT_MIN_SPEAKERS`, `_MAX_SPEAKERS` | none | bound the speaker search |
| `ELIDE_BENTO_STT_MAX_DURATION_SECONDS` | `3600` | reject longer clips |
| `ELIDE_BENTO_STT_MAX_BYTES` | 512 MiB | reject larger payloads |
| `ELIDE_BENTO_STT_BACKEND` | `faster_whisper` | the backend implementation |

## Run locally

```bash
make sync          # once: the tooling, plus each service's own .venv
make serve-stt
```

Or, from the repository root, after `make requirements`:

```bash
uv run --project packages/elide-stt bentoml serve elide_stt.service:SttService --reload
```

The model downloads on first start. To run the published image with a
warmed cache, see [`docker/`](../../docker).

## Tests

The default suite fakes the model. The `real`-marked tests transcribe a
pinned LibriSpeech clip with `tiny`, with a regional language hint, and
load again with the Hub offline; CI's `real-models` job runs them when
this service or `elide-core` changes:

```bash
uv run --project packages/elide-stt pytest packages/elide-stt -m real
```

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

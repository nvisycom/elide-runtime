# docker

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Compose configuration for the three inference services, NER, OCR, and speech-to-text, all CPU-only.

## Overview

The published images carry no model weights. Each service has a
one-shot `*-init` partner that warms its cache and exits, and the
service waits for it, so it never starts against an empty cache.

There is one warmer per service, each running that service's own
image, because the three model libraries are not interchangeable and no
one image carries them all: `elide-stt` has no `onnxtr`, and `elide-ocr`
has no `faster_whisper`. Warming in the image that later reads the
cache also guarantees the same library version wrote it.

## Why weights are not baked in

**One default cannot be redistributed.** The diarization model
([`pyannote/speaker-diarization-community-1`](https://huggingface.co/pyannote/speaker-diarization-community-1))
is gated on the Hugging Face Hub: downloading it requires accepting its
terms on an account. An image containing it would bypass a consent gate
its authors set deliberately, whatever its CC-BY-4.0 licence otherwise
permits.

**Baked weights are a default most deployments discard.** Every service
reads its model id from the environment, so an operator pointing at
other weights would pay for about 3 GB of images they never load.

**Offline becomes true.** With the cache warm, every service runs with
`HF_HUB_OFFLINE=1` and resolves from disk, so no request-time traffic
reaches the Hub. On a cold cache that flag cannot work at all.

Each service has its own cache volume: `ner_cache`, `stt_cache`, and
`ocr_cache`, which holds both OnnxTR's cache (built-in architectures,
hash-checked) and a Hugging Face cache (Hub models at a pinned commit).
The services mount them read-only. Only the init containers write, each
to its own volume, so two warmers never race over the same files.

## Quick start

```bash
cp .env.example .env    # optional: every value is already the default
docker compose up -d
```

The first `up` downloads several gigabytes of weights, so the `*-init`
containers run for a while before anything else starts. They are
idempotent: a later `up` finds the volumes warm and exits at once.

The services are then on the host at:

| Service | Port | Endpoint |
| :-- | :-- | :-- |
| NER | 3100 | `POST /recognize` |
| OCR | 3101 | `POST /recognize` |
| STT | 3102 | `POST /transcribe` |

Host ports start at 3100 because 3000 is a common default for a local
web server, and binding there would send `localhost:3000` to that
instead. Inside the compose network every service listens on 3000.

Each also serves `/healthz` (liveness) and `/readyz` (the model has
loaded), and compose gates on `/readyz`. The request shapes are in
[`elide-core`](../packages/elide-core#the-contract).

## When a container is unhealthy

The healthcheck runs `python -m elide_core.readyz`, which exits with a
one-line reason Docker keeps:

```console
$ docker inspect --format '{{json .State.Health}}' elide-ner | jq -r '.Log[-1].Output'
loading: accepted the connection but did not answer in 4s
```

Two reasons need opposite responses, though `docker ps` shows both as
`unhealthy`:

- **`loading: ...`**: the service is up but not serving yet. BentoML
  binds the port before the model finishes loading, so this is normal
  during startup. Wait: `start_period` allows 60 seconds, against a
  measured 5 to 11.
- **`down: ...`**: nothing is listening. The process died or is
  crash-looping, so read `docker logs <container>`.

## Pointing a server at the stack

Inside the compose network the services are reachable as `ner`, `ocr`,
and `stt` on port 3000, which is what a deployment's configuration
expects:

```toml
[[recognizers.ner]]
kind = "bento"
base_url = "http://ner:3000"

[[enrichers.ocr]]
kind = "bento"
base_url = "http://ocr:3000"

[[enrichers.stt]]
kind = "bento"
base_url = "http://stt:3000"
```

Join the server to the `elide` network, or run both stacks under one
compose project. The host ports matter only from outside the network.

## Configuration

See [`.env.example`](.env.example). Every value there is the compose
default, so an unedited copy behaves the same as no `.env` at all. Model
licences are the operator's responsibility: the defaults are Apache-2.0
(NER, OCR) and MIT (STT).

Diarization is off by default. The model is gated, so enabling it takes
three steps:

1. Accept the terms at
   [`pyannote/speaker-diarization-community-1`](https://huggingface.co/pyannote/speaker-diarization-community-1).
2. Create a token on the same account.
3. Set `ELIDE_STT_DIARIZE=true` and `ELIDE_STT_HF_TOKEN=...` in `.env`.

`stt-init` fails with that instruction if the flag is set without a
token, rather than letting the service fail its healthcheck later with
a `401` buried in a traceback.

## Development

To run images built from the working tree instead of published ones:

```bash
make services-image      # bentoml build --containerize, all three
docker compose -f compose.yaml -f compose.dev.yaml up -d
```

BentoML builds each image from its `service.py` and `bentofile.yaml`,
not a Dockerfile, so `docker build` cannot produce them and the override
has no `build:` stanza. It changes only the image names, log level, and
pull policy; everything else comes from `compose.yaml`, so a fix there
applies to both.

## Publishing

[`.github/workflows/docker.yml`](../.github/workflows/docker.yml) builds
all three on every pull request that touches the services, scans each
with Trivy, and on a `v*` tag publishes to
`ghcr.io/nvisycom/elide-{ner,ocr,stt}` as `:1.2.3` and a moving
`:latest`. Pin the version in production.

Each tag is a manifest covering `linux/amd64` and `linux/arm64`, so
`docker pull` resolves to the host's architecture. Both are built on
native runners, not under emulation: an emulated PyTorch import is slow
enough that the service never finishes loading its model. The
per-architecture images are also published, suffixed `-amd64` and
`-arm64`; pull one directly only to reproduce a specific architecture.

## Project

- **Changelog**: [CHANGELOG.md](../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

# elide-ocr

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Self-hosted document OCR with word-level geometry, wrapping OnnxTR, published as `ghcr.io/nvisycom/elide-ocr`.

## Overview

`OcrService` turns an image into text and the regions it was printed
in. Redaction has to find a sensitive word on the source image, so what
matters most is a box for every word that stays tied to its text.

It wraps [OnnxTR](https://github.com/felixdittrich92/OnnxTR), which runs
[docTR](https://github.com/mindee/doctr)'s detection and recognition
models on ONNX Runtime, so the image carries no PyTorch. The service
owns model execution and the
[`elide_core.ocr.v1`](../elide-core/src/elide_core/ocr/v1.py) contract,
and [any service speaking it](../elide-core#bringing-your-own-inference)
can replace this one.

## Endpoint

`POST /recognize` takes a list under `requests`, since BentoML batches
concurrent callers. Each item carries a base64 `image` and an optional
`confidence_threshold`, defaulting to zero:

```json
{"requests": [{"image": "<base64>", "confidence_threshold": 0.5}]}
```

The response is an array of `OcrResponse`, each a
`Page → Block → Line → Word` hierarchy. Boxes are image pixels from the
top-left, as `x`, `y`, `width`, and `height`, with an optional
four-point polygon.

Confidence filters words. A line left with no words, and a block left
with no lines, is removed, and the surviving line and block boxes are
recomputed from their children, so text and geometry agree. The
[Rust adapter](../../crates/adapter/elide-bentoml/src/ocr/response.rs)
flattens the hierarchy into regions: words where present, a line with
no words, a block with no lines, so a backend reporting only coarser
regions still loses no text.

## Choosing the model

Beyond [what every model must meet](../elide-core#what-every-model-must-meet),
this service needs:

- **Word-level geometry.** The runtime blacks out the pixels where a
  sensitive word was printed, so each word needs its own box, kept with
  its text.
- **Every character of a name.** A name read with one letter wrong does
  not match, and a letter outside the model's vocabulary can never be
  read, so the vocabulary is a hard limit on what it can protect.
- **Faithful text.** A model that corrects or fills in plausible text
  breaks the match between text and location.
- **Scans as they arrive**: low resolution, blur, compression, noise,
  slight skew, faint ink.
- **A small image.** OCR is the service most likely to be scaled out.

### Options considered

| Option | Licence | Scripts | Verdict |
|---|---|---|---|
| **OnnxTR, multilingual `parseq`** | Apache-2.0 | Latin, 12 European languages | **Chosen.** Word geometry, the best measured accuracy on personal data, no PyTorch |
| OnnxTR, `crnn_vgg16_bn` (the previous default) | Apache-2.0 | Latin, French vocabulary | Faster, but cannot read `á`, `ä`, `ł`, or `Ł` |
| OnnxTR, `parseq` (built-in) | Apache-2.0 | Latin, French vocabulary | The same vocabulary limit, and no more accurate here |
| docTR on PyTorch | Apache-2.0 | Same models | The same models in an image twice the size (2.15 GB against 1.08 GB) |
| PaddleOCR (PP-OCRv5) | Apache-2.0 | Many, Cyrillic included | The strongest candidate beyond Latin; needs the Paddle runtime or an ONNX export, not yet evaluated |
| Tesseract | Apache-2.0 | 100+ | Word boxes and broad language packs; not evaluated |
| EasyOCR | Apache-2.0 | 80+ | Needs PyTorch; not evaluated |
| Surya | Apache-2.0 code, OpenRAIL-M weights | 90+ | The weights are free only below $5M in funding or revenue |
| Vision-language models | Various | Many | No reliable word boxes, and they can produce text that is not on the page |
| Hosted ([Textract](../../crates/adapter/elide-aws-textract), [Document AI](../../crates/adapter/elide-google-document-ai)) | Service terms | Many | The image leaves the deployment; adapters for operators who accept that |

### Why OnnxTR's multilingual `parseq`

OnnxTR keeps docTR's hierarchy with a box for every word, which maps
onto the contract directly. Detection is the built-in `db_resnet50`.
For recognition, every built-in model has a French vocabulary, without
`á`, `ä`, `ł`, or `Ł`, so names such as García, Schäfer, Nováková, or
Łukasz are unreadable however clean the scan. The default is docTR's
multilingual `parseq`, `Felix92/onnxtr-parseq-multilingual-v1` at a
pinned commit (Apache-2.0, published by OnnxTR's maintainer), covering
English, Danish, French, Italian, Spanish, German, Portuguese, Czech,
Polish, Dutch, Norwegian, and Finnish.

It was compared with the two strongest built-ins on synthetic A4 pages
at 200 dpi with exact ground truth: five fonts, each under seven
conditions (clean, 150 dpi, Gaussian blur, JPEG at quality 30,
salt-and-pepper noise, a 1° rotation, faint ink), with `db_resnet50`
detection throughout. A personal-data token counts as read only if
every one of its words came back exactly, which is what a redaction
match needs.

| Recognizer | Word recall | Character error | Personal-data tokens read |
|---|---|---|---|
| `crnn_vgg16_bn` | 0.930 | 0.020 | 0.755 |
| `parseq` (French) | 0.932 | 0.020 | 0.762 |
| multilingual `parseq` | 0.949 | 0.017 | 0.889 |

These are means over the seven conditions. On clean pages the
multilingual model read every name (the built-ins 0.62) and 0.91 of
email addresses (against 0.41 and 0.50).

### Known gaps

- **Latin script only.** No Cyrillic, Greek, or non-European scripts,
  and no Hungarian `ő`. Such a document is read partly or not at all.
- **Weaker on some formats.** IBANs (0.72 against 0.80) and amounts
  (0.93 against 0.98) read less reliably than with `crnn_vgg16_bn`, and
  heavy salt-and-pepper noise costs more recall (0.890 against 0.913).
- **Slower.** About 12 seconds per dense page on CPU, against 7 for
  `crnn_vgg16_bn`.
- **Synthetic evaluation.** Generated pages, not a deployment's scans;
  it should be measured again on real ones.
- **Detection not compared.** `db_resnet50` was held fixed.
- **Straight pages assumed.** The predictor uses OnnxTR's default
  construction and does not correct page orientation. The contract and
  projection accept rotated polygons, but the shipped predictor does
  not enable the mode that emits them.

### When to revisit

- Documents in Cyrillic or Greek: PaddleOCR is the first candidate.
- A real-scan evaluation showing the IBAN and amount weakness matters,
  which could justify a format-specific second pass.
- A GPU deployment, where the speed difference stops mattering.
- A newer multilingual docTR release.

## How it runs

The engine builds one predictor at startup and reuses it. Each model is
named one of two ways, and both pin the weights:

- **A built-in OnnxTR architecture**, such as `db_resnet50`. Its weights
  are OnnxTR's release assets, each checked against a SHA-256 in its
  filename on download and on every cache hit, so the `onnxtr` version
  in the lockfile pins them. They are cached in `ONNXTR_CACHE_DIR`.
- **A Hugging Face model pinned to a full commit**,
  `<owner>/<repo>@<40-hex sha>`, loaded through OnnxTR's `from_hub`. A
  branch, a tag, or a short sha is rejected at startup, since each can
  name different weights tomorrow. They are cached under `HF_HOME`, and
  with `HF_HUB_OFFLINE=1` a pinned commit resolves from disk. A local
  path is not accepted, so every deployment's weights trace back to a
  published revision.

The warmer builds the service's own engine, OnnxTR's only public way to
fill either cache, so it fetches exactly what the service loads.

**Devices.** The ONNX Runtime provider is always named: left to
choose, OnnxTR prefers CoreML where it exists, and CoreML cannot build
`parseq`. `cuda` needs an image built with `onnxruntime-gpu`, which
cannot share an environment with the CPU runtime; without it, startup
fails rather than falling back to CPU unannounced.

**One image at a time.** BentoML dispatches up to 3 images per window,
with 15 seconds of queue latency and a 60-second timeout, and the
[pipeline](src/elide_ocr/inference/pipeline.py) runs them one after
another. On CPU one predictor call over a window is slower than a call
per image: over 16 A4 pages at 200 dpi, it took 1.9 to 2.4 times as long
and peaked 0.7 to 1.7 GiB higher, whatever the batch size, since ONNX
Runtime already spreads one page across every core. A GPU image would
need measuring again. So a larger window adds waiting rather than
throughput, and the window is sized to the timeout: 15 seconds queued
plus three dense pages at about 12 seconds each is 51. A slower host or
denser pages need a smaller window or a longer timeout, and a caller
with more pages splits them across requests.

**Failures.** Malformed base64, unidentified images, known corrupt or
truncated decoder errors, and Pillow's decompression limit are input
rejections: counted in the rejection metrics, and returned as `400`.
Operational failures, such as running out of memory, are server
errors. A failure fails the whole dispatched call.

**Scope.** The service recognizes text and geometry. It does no block
classification, table reconstruction, or text correction, so OCR errors
can still reach detection.

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `ELIDE_BENTO_OCR_DETECTION` | `db_resnet50` | detection model |
| `ELIDE_BENTO_OCR_RECOGNITION` | `Felix92/onnxtr-parseq-multilingual-v1@7d7329948dbcff02637a3eb9c14ae0c4440c5ed0` | recognition model |
| `ELIDE_BENTO_OCR_DEVICE` | `cpu` | `cpu` or `cuda` |
| `ELIDE_BENTO_OCR_BACKEND` | `onnxtr` | the backend implementation |
| `ONNXTR_CACHE_DIR` | `~/.cache/onnxtr` | OnnxTR's weight cache |
| `HF_HOME` | `~/.cache/huggingface` | the Hugging Face cache |
| `LOG_LEVEL` | `INFO` | logging level |

## Run locally

```bash
make sync          # once: the tooling, plus each service's own .venv
make serve-ocr
```

Or, from the repository root, after `make requirements`:

```bash
uv run --project packages/elide-ocr bentoml serve elide_ocr.service:OcrService --reload
```

The weights download on first start. To run the published image with a
warmed cache, see [`docker/`](../../docker).

## Tests

The default suite fakes the predictor. The `real`-marked tests load the
default weights, read accented names off a rendered page, and load
again with the Hub offline; CI's `real-models` job runs them when this
service or `elide-core` changes:

```bash
uv run --project packages/elide-ocr pytest packages/elide-ocr -m real
```

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)

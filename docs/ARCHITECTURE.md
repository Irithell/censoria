<h1 align="center">Architecture and Protocol</h1>

<p align="center">
  <a href="../README.md"><img src="https://img.shields.io/badge/README-1e1e2e?style=flat-square&logo=github&logoColor=cdd6f4" alt="README" /></a>
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/Architecture-89b4fa?style=flat-square&logo=readthedocs&logoColor=181825" alt="Architecture" /></a>
  <a href="ERROR_CODES.md"><img src="https://img.shields.io/badge/Error_Codes-1e1e2e?style=flat-square&logo=data:image/svg%2bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyNCIgaGVpZ2h0PSIyNCIgdmlld0JveD0iMCAwIDI0IDI0IiBmaWxsPSJub25lIiBzdHJva2U9IiNmMzhiYTgiIHN0cm9rZS13aWR0aD0iMiIgc3Ryb2tlLWxpbmVjYXA9InJvdW5kIiBzdHJva2UtbGluZWpvaW49InJvdW5kIj48cGF0aCBkPSJNMjIgMTdhMiAyIDAgMCAxLTIgMkg2LjgyOGEyIDIgMCAwIDAtMS40MTQuNTg2bC0yLjIwMiAyLjIwMkEuNzEuNzEgMCAwIDEgMiAyMS4yODZWNWEyIDIgMCAwIDEgMi0yaDE2YTIgMiAwIDAgMSAyIDJ6Ii8+PHBhdGggZD0iTTEyIDE1aC4wMSIvPjxwYXRoIGQ9Ik0xMiA3djQiLz48L3N2Zz4=" alt="Error Codes" /></a>
  <a href="BENCHMARKS.md"><img src="https://img.shields.io/badge/Benchmarks-1e1e2e?style=flat-square&logo=speedtest&logoColor=a6e3a1" alt="Benchmarks" /></a>
</p>

---

## Table of Contents

<div align="center">

[![Source Layout](https://img.shields.io/badge/Source_Layout-1e1e2e?style=for-the-badge&labelColor=89b4fa&color=181825)](#source-layout)
[![Classify Pipeline](https://img.shields.io/badge/Classify_Pipeline-1e1e2e?style=for-the-badge&labelColor=b4befe&color=181825)](#processing-pipeline-classify)
[![Algorithmic Details](https://img.shields.io/badge/Algorithmic_Details-1e1e2e?style=for-the-badge&labelColor=cba6f7&color=181825)](#algorithmic-details)
[![Model Spec](https://img.shields.io/badge/Model_Spec-1e1e2e?style=for-the-badge&labelColor=a6e3a1&color=181825)](#model-spec-modeljson)
[![Model Packages](https://img.shields.io/badge/Model_Packages-1e1e2e?style=for-the-badge&labelColor=f9e2af&color=181825)](#model-packages-manifestjson)
[![Worker Protocol](https://img.shields.io/badge/Worker_Protocol-1e1e2e?style=for-the-badge&labelColor=fab387&color=181825)](#worker-protocol-censoria-worker)

</div>

---

Terms such as model, model spec, category, and runtime are defined in [Concepts](../README.md#concepts).

## Source Layout

```text
src/main.rs        CLI subcommand dispatch, help screen, models, doctor, and version
src/config.rs      Flag and environment loading
src/classify.rs    Runtime and model selection, input reading, directory expansion, classify orchestration
src/completions.rs Shell completion scripts (bash, zsh, fish)
src/worker.rs      stdio worker: stdin reader, bounded queue, thread pool, request dispatch, signal shutdown
src/update.rs      censoria update: GitHub release lookup, download, checksum, file replacement with rollback
src/packages.rs    censoria models available, install, and update: manifest, version detection
src/errors.rs      Typed error catalog
src/model.rs       model.json parsing and validation, SHA-256 check, ONNX Runtime session pool, postprocessing
src/preprocess.rs  Decoding (JPEG, PNG, WebP), EXIF orientation, resize, center crop, normalization
```

Dependencies: `ort` (`load-dynamic`, C API 31), `image` (decoders only), `fast_image_resize`, `sha2`, `serde`/`serde_json`, `lexopt`, `base64`, and `ctrlc` (signals). `update` and `models install` add `ureq` with `rustls` (`ring` provider, `webpki-roots` certificates), `tar`, and `flate2`; on Windows, `update` also uses `zip`. The ONNX Runtime library is loaded at runtime; it is not linked into the binary.

## Processing Pipeline (`classify`)

```text
[File, stdin, or image_base64]
        │
        ▼  size validation (--max-bytes)
[decode]  format detected from content, dimension limit 16384, EXIF orientation, alpha dropped
        │
        ▼
[resize]  exact W×H, or shorter side = size (longer side truncated)
        │   convolution: nearest, bilinear, or Catmull-Rom bicubic
        ▼
[center crop]  offset = round_half_to_even((resized - crop) / 2)
        │
        ▼
[normalize]  (pixel * scale - mean) / std per channel, RGB or BGR, NCHW or NHWC
        │
        ▼  free session from the model's pool (timings_ms.wait)
[ONNX Runtime session]  input and output selected by the names in model.json
        │
        ▼
[postprocess]  optional softmax, score per label, category score = sum of the labels of each category
        │
        ▼  with several models: preprocess → session → postprocess again per model, on the same decoded image
[combine]  per category: mean or max of the models that declare it, or none
```

The models of one image run one after another, in the order given; one session already uses every core, so running them at once would add memory without speed. The CLI loads the models once per process and classifies the files one after another. The worker keeps every model it has used loaded between requests.

## Algorithmic Details

1. **Training-equivalent preprocessing:** the resize and crop rules follow torchvision's `Resize(int)` and `CenterCrop`, which timm and most PyTorch image models use at evaluation time. The shorter side is scaled to `size` and the longer side is truncated, not rounded; the crop offset rounds half to even. A model exported from PyTorch therefore receives the tensor it was evaluated with.
2. **Decoder differences:** JPEG decoders differ by a few intensity levels on some pixels. Compared with Pillow (`libjpeg-turbo`) on the same JPEG files, scores differ by a median of 0.0003 to 0.002 depending on the model, and no tested image crossed the 0.5 threshold. On identical pixels the difference is below 0.005.
3. **Same results on every platform:** decoding, resizing, and normalization are pure Rust with no platform-specific code path, and the ONNX Runtime CPU provider is deterministic for a fixed thread count. Scores of the bundled models on Linux amd64 and Android arm64 match to 6 decimals. Models with 8-bit weights (`freepik-nsfw`, `ateeqq-gore`) use different integer instructions on each CPU, so their scores can differ by a few hundred-thousandths.
4. **Session pool:** each model has `--sessions` ONNX Runtime sessions. A session runs one inference at a time; a request takes any idle session, or waits on the next one in turn. `timings_ms.wait` reports that wait. Changing `--intra-threads` can change the last decimal of a score, because floating-point sums run in a different order.
5. **Model integrity:** `model.onnx` is read once per load. When `model.json` has `sha256`, the hash of the file is compared before any session is created, and a mismatch stops the load with `ERR_MODEL_INVALID`. Hashing adds about 100 ms per 22 MB model on a desktop CPU, once per process for the CLI and once per model for the worker.

## Model Spec (`model.json`)

```json
{
  "spec": 2,
  "name": "marqo-384",
  "sha256": "<SHA-256 of model.onnx>",
  "kind": "classifier",
  "source": "free text: where the model comes from and its license",
  "input": {
    "name": "input",
    "layout": "NCHW",
    "resize": { "mode": "shorter_side", "size": 384, "filter": "bicubic" },
    "crop": { "width": 384, "height": 384 },
    "channel_order": "RGB",
    "scale": 0.00392156862745098,
    "mean": [0.5, 0.5, 0.5],
    "std": [0.5, 0.5, 0.5]
  },
  "output": { "name": "logits", "activation": "softmax" },
  "labels": ["NSFW", "SFW"],
  "categories": { "nsfw": ["NSFW"] }
}
```

| Field | Values | Rule |
| :--- | :--- | :--- |
| `spec` | `1`, `2` | Format version of `model.json`. Required. `1` has `positive`, `2` has `categories`. |
| `name` | `string` | Must equal the directory name. |
| `sha256` | 64 hex characters | Optional. SHA-256 of `model.onnx`, checked on every load. |
| `kind` | `classifier` | Type of model output. |
| `source` | `string` | Optional. Origin and license of the model, shown by `censoria models`. |
| `input.name` | `string` | Must be an input of `model.onnx`. |
| `input.layout` | `NCHW`, `NHWC` | Tensor shape `[1,3,H,W]` or `[1,H,W,3]`. |
| `input.resize` | `{"mode":"exact","width","height","filter"}` or `{"mode":"shorter_side","size","filter"}` | `filter`: `nearest`, `bilinear`, or `bicubic`. |
| `input.crop` | `width`, `height` | Center crop; non-zero and not larger than the resized image. |
| `input.channel_order` | `RGB`, `BGR` | Channel order of the tensor. |
| `input.scale`, `input.mean`, `input.std` | numbers; 3 values each for `mean` and `std` | `(pixel * scale - mean) / std` with `pixel` in 0–255; `scale` positive, `std` non-zero. |
| `output.name` | `string` | Must be an output of `model.onnx`, with one value per label. |
| `output.activation` | `softmax`, `none` | `none` when the model already outputs probabilities. |
| `labels` | non-empty, unique | In output order. |
| `categories` | object: category name to a non-empty list of `labels` | `spec` 2. Each category score is the sum of its labels. Names use `a-z`, `0-9`, and `_`; `nsfw` is the one reported as `nsfw_score`. A label can be in several categories or in none. |
| `positive` | non-empty subset of `labels` | `spec` 1. Same as `"categories": { "nsfw": [...] }`. |

`censoria` `v0.1.0` reads only `spec` 1 and rejects `spec` 2 with `ERR_MODEL_INVALID`, so it never reports another category as `nsfw_score`. Use `spec` 1 for a model that covers only nudity and must work with `v0.1.0`.

## Model Packages (`manifest.json`)

The `models` release holds one `<name>-v<version>.tar.gz` per published version, with `<name>/model.json`, `<name>/model.onnx`, and `<name>/LICENSE`, and a `manifest.json` that describes them:

```json
{
  "manifest": 1,
  "models": [
    {
      "name": "marqo-384",
      "version": 1,
      "license": "Apache-2.0",
      "size": 20784026,
      "sha256": "<SHA-256 of the package>",
      "model": { "spec": 1, "name": "marqo-384" }
    }
  ]
}
```

`model` is the whole `model.json` of the package (shortened above). It serves two purposes:

- **Compatibility:** a version is offered only if this binary accepts its `model.json`, so a model with a newer `spec` is never installed by a binary that cannot run it.
- **Installed version:** an installed model is version N when its `model.json` has the same content as the one in the manifest, whatever its formatting, and its `model.onnx` matches the `sha256` in it. Anything else counts as modified. No record of installed versions is kept.

The manifest has a fixed URL and does not use the GitHub API, so it does not count against the API rate limit. Published packages never change; new weights or a new `model.json` are a new version.

## Worker Protocol (`censoria worker`)

Line-delimited JSON over `stdin` and `stdout`. One thread reads `stdin` into a queue of `--concurrency` slots, and `--concurrency` threads take requests from it, so reading pauses while every thread is busy. Writes to `stdout` are serialized and flushed after each line. A request line longer than `--max-bytes * 4/3 + 4096` bytes (unlimited when `--max-bytes` is 0) receives an `ERR_INVALID_REQUEST` response without `id`, and the rest of that line is discarded.

On `stdin` EOF the worker finishes every request already read and exits 0.

Shutdown on a signal:

1. The first `SIGINT` or `SIGTERM` sets the worker to stopping. Each request is tracked from the moment its line is read until its response is written.
2. A request taken from the queue while stopping, including one read after the signal, is answered with `ERR_SHUTTING_DOWN` without running.
3. Running requests continue until they finish, until `--shutdown-timeout-ms` elapses (0: no limit), or until a second `SIGINT` or `SIGTERM`.
4. Every request still tracked is answered with `ERR_SHUTTING_DOWN`, in the order it was read, and the process exits: 1 if any request received `ERR_SHUTTING_DOWN`, 0 otherwise. A running inference is not interrupted; the process ends with it, and its result is discarded.

Responses are written under one lock, and a request is answered only once, so a response finished during the shutdown is dropped instead of duplicated, and no line is cut. The reader blocks while the queue (`--concurrency` entries) is full, so lines still unread in `stdin` when the process exits get no response. On Windows the same applies to Ctrl+C, Ctrl+Break, and closing the console; `TerminateProcess` cannot be intercepted.

### Supported Operations

| `op` | Required Fields | Optional Fields |
| :--- | :--- | :--- |
| `classify` | `file_path` or `image_base64` (not both) | `id`, `model` or `models` (not both), `combine` |
| `models` | — | `id` |
| `version` | — | `id` |
| `ping` | — | `id` |

`id` is optional and can be any JSON value; when present, it is copied unchanged into the response. Requests are dispatched concurrently and are not guaranteed to run in arrival order, even with `--concurrency 1`. Always send a unique `id` when more than one request can be in flight, otherwise responses cannot be matched.

`model` is one model name and `models` a non-empty array of names; without either, the request uses `--model`, or the only model in `--models-dir`. `combine` (`mean`, `max`, or `none`; applied to each category) defaults to `--combine`. A name listed twice, an empty `models`, or an unknown `combine` is rejected with `ERR_INVALID_REQUEST`. `file_path` is read by the worker process, relative to its working directory; `-` is not accepted. `image_base64` carries the raw bytes of an image file encoded as standard Base64 with padding; URL-safe or unpadded Base64 is rejected with `ERR_INVALID_INPUT`. The `classify` data is the same object as in the CLI.

A malformed line or an unknown `op` produces an `ERR_INVALID_REQUEST` response. See [Error Codes](ERROR_CODES.md).

### Request and Response Examples

```json
{"id":"a","op":"classify","model":"marqo-384","file_path":"./photo.jpg"}
{"id":"a","ok":true,"data":{"model":"marqo-384","nsfw_score":0.953722,"category_scores":{"nsfw":0.953722},"scores":{"NSFW":0.953722,"SFW":0.046278},"image":{"width":862,"height":738},"timings_ms":{"decode":8.1,"preprocess":2.9,"wait":0.0,"inference":104.0,"total":115.0}}}
```

```json
{"id":"b","op":"classify","model":"open-nsfw","image_base64":"<base64-encoded image bytes>"}
{"id":"b","ok":true,"data":{"model":"open-nsfw","nsfw_score":0.001906,"category_scores":{"nsfw":0.001906},"scores":{"nsfw":0.001906,"sfw":0.998094},"image":{"width":452,"height":678},"timings_ms":{"decode":2.4,"preprocess":1.6,"wait":0.0,"inference":14.2,"total":18.3}}}
```

```json
{"id":"c","op":"classify","models":["open-nsfw","marqo-384"],"combine":"max","file_path":"./photo.jpg"}
{"id":"c","ok":true,"data":{"models":["open-nsfw","marqo-384"],"combine":"max","nsfw_score":0.11286,"category_scores":{"nsfw":0.11286},"results":[{"model":"open-nsfw","nsfw_score":0.036631,"category_scores":{"nsfw":0.036631},"scores":{"nsfw":0.036631,"sfw":0.963369},"timings_ms":{"preprocess":1.4,"wait":0.0,"inference":71.4}},{"model":"marqo-384","nsfw_score":0.11286,"category_scores":{"nsfw":0.11286},"scores":{"NSFW":0.11286,"SFW":0.88714},"timings_ms":{"preprocess":6.4,"wait":0.0,"inference":168.8}}],"image":{"width":687,"height":1200},"timings_ms":{"decode":24.5,"total":272.5}}}
```

```json
{"id":4,"op":"frob"}
{"id":4,"ok":false,"error":{"code":"ERR_INVALID_REQUEST","message":"ERR_INVALID_REQUEST: unknown op \"frob\" (ops: classify, models, version, ping)"}}
```

```json
{"id":1,"op":"ping"}
{"id":1,"ok":true,"data":{"pong":true}}
```

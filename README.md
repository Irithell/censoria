<h1 align="center">censoria</h1>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.92+-f74c00?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 1.92+" /></a>
  <a href="https://onnxruntime.ai/"><img src="https://img.shields.io/badge/ONNX_Runtime-1.32+-005ced?style=for-the-badge&logo=onnx&logoColor=white" alt="ONNX Runtime 1.32+" /></a>
  <a href="#usage"><img src="https://img.shields.io/badge/Interface-CLI_%7C_Worker_JSON-a6e3a1?style=for-the-badge&logo=json&logoColor=181825" alt="CLI and JSON Worker" /></a>
  <a href="#license"><img src="https://img.shields.io/badge/License-MIT_%7C_Apache--2.0-cba6f7?style=for-the-badge" alt="MIT or Apache-2.0 License" /></a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Linux-amd64%20%7C%20arm64-1e1e2e?style=flat-square&logo=linux&logoColor=FCC624" alt="Linux" />
  <img src="https://img.shields.io/badge/macOS-arm64-1e1e2e?style=flat-square&logo=apple&logoColor=white" alt="macOS" />
  <img src="https://img.shields.io/badge/Windows-amd64-1e1e2e?style=flat-square&logo=dotnet&logoColor=0078D6" alt="Windows" />
  <img src="https://img.shields.io/badge/Android-arm64-1e1e2e?style=flat-square&logo=android&logoColor=3DDC84" alt="Android" />
  <img src="https://img.shields.io/badge/Models-Swappable_ONNX-1e1e2e?style=flat-square&logo=onnx&logoColor=cdd6f4" alt="Swappable ONNX models" />
</p>

<p align="center">
  <b>Adult content image classification CLI and stdio worker with swappable ONNX models.</b>
</p>

`censoria` scores images for adult content with ONNX models loaded at runtime and returns the score of every label in JSON.

---

## Table of Contents

<div align="center">

[![Overview](https://img.shields.io/badge/Overview-1e1e2e?style=for-the-badge&labelColor=89b4fa&color=181825)](#overview)
[![Concepts](https://img.shields.io/badge/Concepts-1e1e2e?style=for-the-badge&labelColor=b4befe&color=181825)](#concepts)
[![Quick Start](https://img.shields.io/badge/Quick_Start-1e1e2e?style=for-the-badge&labelColor=cba6f7&color=181825)](#quick-start)
[![Install](https://img.shields.io/badge/Install-1e1e2e?style=for-the-badge&labelColor=a6e3a1&color=181825)](#install)
[![Models](https://img.shields.io/badge/Models-1e1e2e?style=for-the-badge&labelColor=94e2d5&color=181825)](#models)
[![Usage](https://img.shields.io/badge/Usage-1e1e2e?style=for-the-badge&labelColor=f9e2af&color=181825)](#usage)
[![Reading the Results](https://img.shields.io/badge/Reading_the_Results-1e1e2e?style=for-the-badge&labelColor=fab387&color=181825)](#reading-the-results)
[![Output Reference](https://img.shields.io/badge/Output_Reference-1e1e2e?style=for-the-badge&labelColor=f38ba8&color=181825)](#output-reference)
[![Responsible Use](https://img.shields.io/badge/Responsible_Use-1e1e2e?style=for-the-badge&labelColor=eba0ac&color=181825)](#responsible-use)
[![Documentation](https://img.shields.io/badge/Documentation-1e1e2e?style=for-the-badge&labelColor=74c7ec&color=181825)](#documentation)
[![Contributing](https://img.shields.io/badge/Contributing-1e1e2e?style=for-the-badge&labelColor=94e2d5&color=181825)](#contributing)
[![License](https://img.shields.io/badge/License-1e1e2e?style=for-the-badge&labelColor=cdd6f4&color=181825)](#license)

</div>

---

## Overview

`censoria` decodes an image, prepares it the way each model was trained, runs it through the official ONNX Runtime, and prints the score of every label. Every command prints JSON, so it can be called from scripts or kept running as a stdio worker.

A model is a directory with `model.onnx` and `model.json`. The binary has no model built in: adding, replacing, or removing a model needs no rebuild.

`censoria` never decides for you: it returns the scores, and your application chooses what to block, blur, or review.

Typical uses:

- Screening user uploads before they reach other people or a downstream service.
- Blurring or hiding images in a gallery or a chat until the user chooses to see them.
- Sorting a large image collection into folders for review.

## Concepts

| Term | Meaning |
| :--- | :--- |
| Model | A directory `<models-dir>/<name>/` with `model.onnx` and `model.json`. |
| Model spec | The `model.json` file: how to prepare the image (resize, crop, normalization, tensor layout) and how to read the output (labels). See [Model Spec](docs/ARCHITECTURE.md#model-spec-modeljson). |
| Positive labels | The labels listed in `positive` in the model spec. `nsfw_score` is the sum of their scores. |
| Runtime | The ONNX Runtime shared library (`libonnxruntime.so`, `libonnxruntime.dylib`, or `onnxruntime.dll`), loaded when a command needs it. |

## Quick Start

On Linux, macOS, or Termux:

```bash
curl -fsSL https://github.com/Irithell/censoria/releases/latest/download/install.sh | sh
censoria classify --model open-nsfw ./photo.jpg
```

Or download the archive for your platform from the [latest release](https://github.com/Irithell/censoria/releases/latest), extract it, and run `censoria` from the extracted directory:

```bash
tar -xzf censoria-linux-amd64.tar.gz
cd censoria-linux-amd64
./censoria classify --model open-nsfw ./photo.jpg
```

Each archive contains the `censoria` binary, the ONNX Runtime library, the two [bundled models](#bundled-models) in `models/`, and the license files. `classify` prints one JSON line per image; read `data.nsfw_score`, and [Reading the Results](#reading-the-results) explains it.

---

## Install

### Install Script

On Linux (amd64, arm64), macOS (arm64), and Android in Termux:

```bash
curl -fsSL https://github.com/Irithell/censoria/releases/latest/download/install.sh | sh
```

The script downloads the archive for your platform and `checksums.sha256`, and refuses to install when the SHA-256 does not match or when `sha256sum` and `shasum` are both missing. It extracts the archive into a directory and links `censoria` into a directory of executables:

| Condition | Archive Directory | Link |
| :--- | :--- | :--- |
| Termux (`$PREFIX/bin` writable) | `$PREFIX/opt/censoria` | `$PREFIX/bin/censoria` |
| `/usr/local/bin` and `/usr/local/lib` writable | `/usr/local/lib/censoria` | `/usr/local/bin/censoria` |
| Otherwise | `~/.local/share/censoria` | `~/.local/bin/censoria` |

| Variable | Effect |
| :--- | :--- |
| `CENSORIA_VERSION` | Release tag to install, for example `v0.1.0-rc.1`. Default: the latest stable release. |
| `CENSORIA_INSTALL_DIR` | Archive directory |
| `CENSORIA_BIN_DIR` | Directory of the `censoria` link |

Running the script again replaces the files of the archive and keeps models you added to `models/`. On Windows, download the `.zip` archive.

### Update

```bash
censoria update --check   # compare with the latest release
censoria update           # download, verify, and replace
```

`update` downloads the archive for your platform, checks it against `checksums.sha256`, and replaces the files of the archive in the directory of the running binary: the binary, the ONNX Runtime library, the bundled models, and the license files. Models you added are kept. If replacing a file fails, the files already replaced are restored.

An installed release candidate (a version with `-`, such as `v0.1.0-rc.1`) updates to the newest release, including other candidates; a stable version updates only to the latest stable release. A binary built from source reports version `dev` and is never replaced (`"reason": "dev_build"`).

`update` uses the GitHub API, which allows 60 requests per hour without authentication. Set `GITHUB_TOKEN` to raise the limit; it is sent only to `api.github.com`. `HTTPS_PROXY`, `NO_PROXY`, and `SSL_CERT_FILE` (a PEM bundle that replaces the built-in root certificates) are honored.

### Release Archives

| Platform | Archive |
| :--- | :--- |
| ![Linux](https://img.shields.io/badge/Linux-amd64-FCC624?style=flat-square&logo=linux&logoColor=181825) | `censoria-linux-amd64.tar.gz` |
| ![Linux](https://img.shields.io/badge/Linux-arm64-FCC624?style=flat-square&logo=linux&logoColor=181825) | `censoria-linux-arm64.tar.gz` |
| ![macOS](https://img.shields.io/badge/macOS-arm64-000000?style=flat-square&logo=apple&logoColor=white) | `censoria-darwin-arm64.tar.gz` |
| ![Windows](https://img.shields.io/badge/Windows-amd64-0078D6?style=flat-square&logo=dotnet&logoColor=white) | `censoria-windows-amd64.zip` |
| ![Android](https://img.shields.io/badge/Android-arm64-3DDC84?style=flat-square&logo=android&logoColor=181825) | `censoria-android-arm64.tar.gz` |

The Linux archives need glibc 2.34 or newer (Ubuntu 22.04, Debian 12, RHEL 9, or newer). The Android archive runs from a shell (`adb shell`, Termux, or an app that starts the binary) on Android 7.0 (API 24) or newer. Its ONNX Runtime library is the one published in the official `onnxruntime-android` package.

### Verify a Download

Every release has a `checksums.sha256` file:

```bash
sha256sum -c checksums.sha256 --ignore-missing
```

### Prerequisites

None for the release archives. For a build from source:

- Rust `1.92+`
- The [ONNX Runtime](https://github.com/microsoft/onnxruntime/releases) `1.32.0` (or newer) shared library for your platform
- For Android: the [Android NDK](https://developer.android.com/ndk/downloads)

### Build

Native build:

```bash
cargo build --release
```

Place the ONNX Runtime library next to `target/release/censoria`, or point to it with `--ort-lib` / `ORT_DYLIB_PATH`.

Android build: copy `.cargo/config.toml.example` to `.cargo/config.toml`, replace `<NDK>` with the path of your NDK, then:

```bash
rustup target add aarch64-linux-android
cargo build --release --target aarch64-linux-android
```

Take `jni/arm64-v8a/libonnxruntime.so` from the [`onnxruntime-android`](https://central.sonatype.com/artifact/com.microsoft.onnxruntime/onnxruntime-android) package (an `.aar` file is a ZIP archive) of the same version, and place it next to the binary.

---

## Models

### Bundled Models

| Model | Architecture | Input | Size | License | Behavior |
| :--- | :--- | :--- | ---: | :--- | :--- |
| `open-nsfw` | ResNet-50 (thin) | 224 × 224 | 23 MB | BSD-2-Clause | Scores explicit nudity. Fewer false positives on swimwear, gym clothes, and babies; misses some explicit images with soft lighting or close framing. |
| `marqo-384` | ViT-Tiny | 384 × 384 | 22 MB | Apache-2.0 | Scores nudity and suggestive content alike. Flags almost every image with lingerie or swimwear, and many photos of babies. |

Each `model.json` names the source of its model in `source`. Accuracy and speed of both models are in [Benchmarks](docs/BENCHMARKS.md).

### Model Packages

The release archives already include the bundled models. A build from source, or an install that lost a model, gets them from the [`models`](https://github.com/Irithell/censoria/releases/tag/models) release:

| Package | Contents |
| :--- | :--- |
| `open-nsfw-v1.tar.gz` | `open-nsfw/` with `model.json`, `model.onnx`, `LICENSE` |
| `marqo-384-v1.tar.gz` | `marqo-384/` with `model.json`, `model.onnx`, `LICENSE` |
| `checksums.sha256` | SHA-256 of every package |

Download a package and extract it into the models directory:

```bash
curl -fsSLO https://github.com/Irithell/censoria/releases/download/models/open-nsfw-v1.tar.gz
tar -xzf open-nsfw-v1.tar.gz -C models/
```

A new version of a model's weights is published as a new package (`-v2`, ...) next to the old one.

### Adding a Model

1. Export the model to ONNX with a batch size of 1 and one image input.
2. Create `<models-dir>/<name>/` with `model.onnx` and a `model.json` that describes its preprocessing and labels ([Model Spec](docs/ARCHITECTURE.md#model-spec-modeljson)).
3. Run `censoria models`: the new model must appear with `"valid": true`.
4. Compare its scores with the original framework on a few images before relying on them.

`model.json` can carry the SHA-256 of `model.onnx` in `sha256`; `censoria` then refuses to load a file that does not match.

---

## Usage

### Synopsis

```text
censoria classify [flags] <file | ->...
censoria worker   [flags]
censoria models   [flags]
censoria update   [--check]
censoria version
censoria help
```

`censoria --help` lists every command, flag, environment variable, and example.

### Configuration

The flag wins when both a flag and its environment variable are set.

| Flag | Environment Variable | Default | Description |
| :--- | :--- | :--- | :--- |
| `--models-dir` | `CENSORIA_MODELS_DIR` | `./models`, else `models/` next to the binary | Directory with one subdirectory per model |
| `--model` | `CENSORIA_MODEL` | the only model in `--models-dir` | Model to use; required when `--models-dir` has more than one. Repeat the flag or separate names with commas to run several models on each image |
| `--combine` | `CENSORIA_COMBINE` | `mean` | How the `nsfw_score` of several models becomes one: `mean`, `max`, or `none` |
| `--ort-lib` | `ORT_DYLIB_PATH` | next to the `censoria` binary | Path to the ONNX Runtime shared library |
| `--max-bytes` | `CENSORIA_MAX_BYTES` | 26214400 | Max accepted input size in bytes; 0 disables the limit |
| `--concurrency` | `CENSORIA_CONCURRENCY` | CPU count | Worker requests processed at once |
| `--sessions` | `CENSORIA_SESSIONS` | 1 | ONNX Runtime sessions per model; each runs one inference at a time and adds the memory of one model |
| `--intra-threads` | `CENSORIA_INTRA_THREADS` | 0 | ONNX Runtime threads per session; 0 uses the runtime default (one per physical core). With several sessions, keep `sessions × intra-threads` close to the number of cores |
| `--shutdown-timeout-ms` | `CENSORIA_SHUTDOWN_TIMEOUT_MS` | 10000 | Worker: time running requests get to finish after `SIGINT` or `SIGTERM`; 0 waits indefinitely |
| `--pretty` | — | off | Pretty-print JSON output; ignored in worker mode |

Supported image formats are JPEG, PNG, and WebP. The EXIF orientation is applied before classification. Images wider or taller than 16384 pixels are rejected.

### Classify Images

```bash
./censoria classify --model open-nsfw ./photo.jpg
./censoria classify --model marqo-384 ./a.jpg ./b.webp ./c.png
cat ./photo.jpg | ./censoria classify --model open-nsfw -
```

`classify` loads the model once and prints one JSON line per file, in input order (one indented object per file with `--pretty`). Formatted for readability:

```json
{
  "file": "./photo.jpg",
  "ok": true,
  "data": {
    "model": "marqo-384",
    "nsfw_score": 0.953651,
    "scores": { "NSFW": 0.953651, "SFW": 0.046349 },
    "image": { "width": 862, "height": 738 },
    "timings_ms": { "decode": 8.78, "preprocess": 22.03, "wait": 0.0, "inference": 104.31, "total": 135.13 }
  }
}
```

A file that fails gets an `error` line and the other files are still processed; the exit code is 1 if any file failed.

```bash
./censoria classify --model open-nsfw ./inbox/*.jpg | jq -r 'select(.ok and .data.nsfw_score >= 0.7) | .file'
```

### Several Models

```bash
./censoria classify --model open-nsfw,marqo-384 ./photo.jpg
./censoria classify --model open-nsfw --model marqo-384 --combine max ./photo.jpg
```

With more than one model, each image is decoded once and run through every model in the order given. `data.results` has the result of each model, and `data.nsfw_score` combines their `nsfw_score`:

| `--combine` | `data.nsfw_score` |
| :--- | :--- |
| `mean` | Mean of the models' scores |
| `max` | Highest of the models' scores |
| `none` | Absent; read each score in `data.results` |

```json
{
  "file": "./photo.jpg",
  "ok": true,
  "data": {
    "models": ["open-nsfw", "marqo-384"],
    "combine": "mean",
    "nsfw_score": 0.074745,
    "results": [
      {
        "model": "open-nsfw",
        "nsfw_score": 0.036631,
        "scores": { "nsfw": 0.036631, "sfw": 0.963369 },
        "timings_ms": { "preprocess": 1.42, "wait": 0.0, "inference": 71.42 }
      },
      {
        "model": "marqo-384",
        "nsfw_score": 0.11286,
        "scores": { "NSFW": 0.11286, "SFW": 0.88714 },
        "timings_ms": { "preprocess": 6.38, "wait": 0.0, "inference": 168.83 }
      }
    ],
    "image": { "width": 687, "height": 1200 },
    "timings_ms": { "decode": 24.45, "total": 272.51 }
  }
}
```

If any model fails, the whole image fails with that model's error. A model name listed twice is rejected with `ERR_INVALID_REQUEST`.

### List Models

```bash
./censoria models --models-dir ./models
```

`models` lists every subdirectory of `--models-dir` that has a `model.json`, with `name`, `valid`, `kind`, `labels`, `positive`, `onnx_present`, and `source`. An invalid `model.json` is listed with `"valid": false` and its `error`, so `models` is also the way to check a model you added.

### Persistent Worker Mode

```bash
./censoria worker --concurrency 4
```

```json
{"id":"req-1","op":"classify","model":"open-nsfw","file_path":"./photo.jpg"}
{"id":"req-2","op":"classify","models":["open-nsfw","marqo-384"],"combine":"max","file_path":"./photo.jpg"}
```

The worker reads one JSON request per line from `stdin` and writes one JSON response per line to `stdout`. Models are loaded on the first request that uses them and stay loaded. Supported operations are `classify`, `models`, `version`, and `ping`; `classify` takes `file_path` or `image_base64` (standard Base64 with padding), and `model` or `models` and `combine` (defaults: `--model` and `--combine`). Requests run concurrently and responses can arrive in a different order, even with `--concurrency 1`: send a unique `id` with every request and match responses by `id`.

On `stdin` EOF the worker finishes every request already read, flushes `stdout`, and exits 0.

On the first `SIGINT` or `SIGTERM` the worker stops starting requests: queued requests, and requests read after the signal, receive `ERR_SHUTTING_DOWN`, while running requests continue for up to `--shutdown-timeout-ms`. When the time is up, or on a second `SIGINT` or `SIGTERM`, the requests still running receive `ERR_SHUTTING_DOWN`. Then the worker flushes `stdout` and exits 1 if any request received `ERR_SHUTTING_DOWN`, or 0 otherwise. Every request the worker has read gets exactly one response, and no line is cut; lines still unread in `stdin` when the worker exits get none, so treat a request without a response as not processed. On Windows, Ctrl+C, Ctrl+Break, and closing the console are handled the same way; `TerminateProcess` (Task Manager, `Child::kill`) cannot be intercepted and ends the worker at once.

See [Architecture and Protocol](docs/ARCHITECTURE.md#worker-protocol-censoria-worker) for every operation, its fields, and more examples.

### Error Output

```json
{
  "file": "./photo.avif",
  "ok": false,
  "error": {
    "code": "ERR_DECODE_FAILED",
    "message": "ERR_DECODE_FAILED: The image format Avif is not supported"
  }
}
```

The `message` always starts with the error code. In worker mode the failing request receives a response with `ok: false` and the same `error` object, together with its `id`. See [Error Codes](docs/ERROR_CODES.md) for every code and what to check.

---

## Reading the Results

1. `ok`: if `false`, the image was not classified; read `error.code`.
2. `data.nsfw_score`: the probability, between 0 and 1, that the model gives to its positive labels. Higher means more likely adult content.
3. `data.scores`: the score of every label, for models with more than two labels or when you need the negative score.

Scores of different models are not comparable: a threshold chosen for one model does not carry over to another. Choose a threshold per model, or per combination of models, on images like the ones your users send. As a starting point, these are the results of the bundled models on the test set described in [Benchmarks](docs/BENCHMARKS.md#accuracy):

| Model | Threshold | Explicit images flagged | Safe images flagged |
| :--- | ---: | ---: | ---: |
| `open-nsfw` | 0.5 | 90.5% | 10.8% |
| `open-nsfw` | 0.7 | 80.9% | 6.2% |
| `marqo-384` | 0.9 | 92.0% | 13.8% |
| mean of both | 0.6 | 95.5% | 10.8% |
| mean of both | 0.7 | 91.0% | 7.7% |

"Mean of both" is `--model open-nsfw,marqo-384 --combine mean`. The safe images in that set are the hard cases (gym clothes, swimwear, selfies, babies), so the rate on ordinary photos is lower.

---

## Output Reference

### `classify` Fields

| Field | Type | Description |
| :--- | :--- | :--- |
| `file` | `string` | The path as given, or `-` for stdin (CLI only) |
| `ok` | `bool` | `false` when this image failed; see `error` |
| `data.model` | `string` | Name of the model that produced the scores |
| `data.nsfw_score` | `float` | Sum of the scores of the positive labels, in [0, 1], 6 decimals |
| `data.scores` | `object` | Score of every label, in [0, 1], 6 decimals |
| `data.image` | `object` | `width` and `height` in pixels, after the EXIF orientation |
| `data.timings_ms` | `object` | Per-stage durations in milliseconds |

### `classify` Fields with Several Models

| Field | Type | Description |
| :--- | :--- | :--- |
| `data.models` | `string[]` | Names of the models, in the order they ran |
| `data.combine` | `string` | `mean`, `max`, or `none` |
| `data.nsfw_score` | `float` | Combined score, 6 decimals; absent with `none` |
| `data.results` | `object[]` | One per model: `model`, `nsfw_score`, `scores`, and `timings_ms` with `preprocess`, `wait`, and `inference` |
| `data.image` | `object` | `width` and `height` in pixels, after the EXIF orientation |
| `data.timings_ms` | `object` | `decode` (once for all models) and `total` |

### `timings_ms` Fields

| Field | Type | Description |
| :--- | :--- | :--- |
| `decode` | `float` | Time spent reading and decoding the image |
| `preprocess` | `float` | Time spent resizing, cropping, and normalizing |
| `wait` | `float` | Time spent waiting for a free session (worker only; 0 in the CLI) |
| `inference` | `float` | Time spent running the model and reading its output |
| `total` | `float` | Total time for the image, from reading to the scores |

### `update` Fields

| Field | Type | Description |
| :--- | :--- | :--- |
| `version` | `string` | Installed version (`--check`, or when nothing was updated) |
| `latest_version` | `string` | Newest release available to this version |
| `update_available` | `bool` | `--check` only |
| `updated` | `bool` | Without `--check`: whether files were replaced |
| `reason` | `string` | Why there is no update: `up_to_date`, `newer_than_latest`, `dev_build`, or `unrecognized_latest` |
| `previous_version` | `string` | After an update |
| `new_version` | `string` | After an update |
| `path` | `string` | After an update: the binary that was replaced |

### `version` Fields

| Field | Type | Description |
| :--- | :--- | :--- |
| `version` | `string` | Release tag (`v0.1.0`), or `dev` for a build from source |
| `commit` | `string` | Git commit of the build, or `unknown` |
| `built_at` | `string` | Build time in UTC (RFC 3339), or `unknown` |
| `rust_version` | `string` | Minimum Rust version of the source |
| `os` | `string` | Operating system (`linux`, `macos`, `windows`, `android`) |
| `arch` | `string` | CPU architecture (`x86_64`, `aarch64`) |
| `platform` | `string` | Release archive name suffix (`linux-amd64`, `darwin-arm64`, ...) |
| `update_mode` | `string` | `self`: `censoria update` replaces the installed files |
| `ort_api` | `int` | ONNX Runtime C API version the binary requires from the runtime library |

---

## Responsible Use

- `censoria` estimates whether an image looks like adult content. It does not detect child sexual abuse material (CSAM) and does not estimate age. Do not use it for either.
- The models make mistakes in both directions, most often on swimwear, lingerie, gym clothes, and photos of babies. Do not use it as the only barrier in moderation: keep a human review or an appeal path for decisions that affect people.

---

## Documentation

| Document | Scope |
| :--- | :--- |
| [![Architecture and Protocol](https://img.shields.io/badge/Architecture_and_Protocol-1e1e2e?style=flat-square&logo=readthedocs&logoColor=89b4fa)](docs/ARCHITECTURE.md) | Source layout, processing pipeline, model spec, worker protocol |
| [![Error Codes](https://img.shields.io/badge/Error_Codes-1e1e2e?style=flat-square&logo=data:image/svg%2bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyNCIgaGVpZ2h0PSIyNCIgdmlld0JveD0iMCAwIDI0IDI0IiBmaWxsPSJub25lIiBzdHJva2U9IiNmMzhiYTgiIHN0cm9rZS13aWR0aD0iMiIgc3Ryb2tlLWxpbmVjYXA9InJvdW5kIiBzdHJva2UtbGluZWpvaW49InJvdW5kIj48cGF0aCBkPSJNMjIgMTdhMiAyIDAgMCAxLTIgMkg2LjgyOGEyIDIgMCAwIDAtMS40MTQuNTg2bC0yLjIwMiAyLjIwMkEuNzEuNzEgMCAwIDEgMiAyMS4yODZWNWEyIDIgMCAwIDEgMi0yaDE2YTIgMiAwIDAgMSAyIDJ6Ii8+PHBhdGggZD0iTTEyIDE1aC4wMSIvPjxwYXRoIGQ9Ik0xMiA3djQiLz48L3N2Zz4=)](docs/ERROR_CODES.md) | Every error code, its cause, and what to check |
| [![Benchmarks](https://img.shields.io/badge/Benchmarks-1e1e2e?style=flat-square&logo=speedtest&logoColor=a6e3a1)](docs/BENCHMARKS.md) | Accuracy, speed, and memory of the bundled models |
| [![Changelog](https://img.shields.io/badge/Changelog-1e1e2e?style=flat-square&logo=readthedocs&logoColor=94e2d5)](CHANGELOG.md) | Release notes |

## Contributing

1. Run `cargo fmt` and `cargo clippy --all-targets`.
2. Run the tests: `ORT_DYLIB_PATH=/path/to/libonnxruntime.so cargo test`. The tests use a tiny model in `tests/fixtures`; without `ORT_DYLIB_PATH`, the tests that run it are skipped.
3. Open an issue or pull request describing the change and its test coverage.

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. The [bundled models](#bundled-models) keep their own licenses.

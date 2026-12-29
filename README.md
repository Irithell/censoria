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
| Category | What a score is about, such as `nsfw` or `gore`. The model spec lists the labels of each category, and the category score is the sum of their scores. `nsfw_score` is the score of `nsfw`. |
| Runtime | The ONNX Runtime shared library (`libonnxruntime.so`, `libonnxruntime.dylib`, or `onnxruntime.dll`), loaded when a command needs it. |

## Quick Start

Linux, macOS, and Android / Termux:

```bash
curl -fsSL https://github.com/Irithell/censoria/releases/latest/download/install.sh | sh
censoria classify --model open-nsfw ./photo.jpg
```

The installer detects your OS and architecture, verifies the SHA-256 checksum, and installs `censoria` with the ONNX Runtime library and the two [bundled models](#bundled-models). Windows, manual downloads, and builds from source are under [Install](#install).

`classify` prints one JSON line per image; read `data.nsfw_score`, and [Reading the Results](#reading-the-results) explains it.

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

Running the script again replaces the program and leaves the installed models as they are: it only adds a bundled model that is missing. On Windows, use a [release archive](#release-archives).

### Update

```bash
censoria update --check   # compare with the latest release
censoria update           # download, verify, and replace
```

`update` downloads the archive for your platform, checks it against `checksums.sha256`, and replaces the files of the archive in the directory of the running binary: the binary, the ONNX Runtime library, and the license files. Installed models are left as they are, and a missing bundled model is added; `censoria models update` updates models. If replacing a file fails, the files already replaced are restored.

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

Each archive contains the `censoria` binary, the ONNX Runtime library, the bundled models in `models/`, and the license files. Extract it and run `censoria` from the extracted directory:

```bash
tar -xzf censoria-linux-amd64.tar.gz
cd censoria-linux-amd64
./censoria classify --model open-nsfw ./photo.jpg
```

The Linux archives need glibc 2.34 or newer (Ubuntu 22.04, Debian 12, RHEL 9, or newer). The Android archive runs from a shell (`adb shell`, Termux, or an app that starts the binary) on Android 7.0 (API 24) or newer. Its ONNX Runtime library is the one published in the official `onnxruntime-android` package.

### Verify a Download

Release assets carry a build provenance attestation: a signed record that the file was built by this repository's release workflow from the tagged commit. Check a downloaded asset with the [GitHub CLI](https://cli.github.com/):

```bash
gh attestation verify censoria-linux-amd64.tar.gz -R Irithell/censoria
```

Every release also has a `checksums.sha256` file:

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

### Optional Models

These models are not in the release archives. Install them by name:

| Model | Category | Architecture | Input | Size | License | Behavior |
| :--- | :--- | :--- | :--- | ---: | :--- | :--- |
| `freepik-nsfw` | `nsfw` | EVA-02 Base | 448 × 448 | 114 MB | MIT | The most accurate model for nudity, in photos and drawings. Flags most lingerie and swimwear in suggestive poses. Takes about 3 s per image on an older desktop CPU and 6 s on a mid-range phone. |
| `ateeqq-gore` | `gore` | SigLIP2 Base | 224 × 224 | 99 MB | Apache-2.0 | Scores blood and wounds. Does not score nudity: combine it with another model. Takes about 0.5 s per image on a desktop CPU and 0.6 s on a phone. |

```bash
censoria models install freepik-nsfw ateeqq-gore
```

| Goal | Command |
| :--- | :--- |
| Nudity, light (phones) | `--model open-nsfw,marqo-384` |
| Nudity, light, and gore | `--model open-nsfw,marqo-384,ateeqq-gore` |
| Nudity, most accurate (desktops, servers) | `--model freepik-nsfw` |
| Nudity, most accurate, and gore | `--model freepik-nsfw,ateeqq-gore` |

Use `freepik-nsfw` without the bundled models: averaging them lowers its accuracy.

Each `model.json` names the source of its model in `source`. Accuracy and speed of every model are in [Benchmarks](docs/BENCHMARKS.md).

### Model Packages

Models are published as packages in the [`models`](https://github.com/Irithell/censoria/releases/tag/models) release, separate from the program. The release archives already include the bundled models; every other model is installed by name:

```bash
censoria models available          # what can be installed
censoria models install marqo-384
censoria models update --check     # compare the installed models with the published ones
censoria models update             # update all of them, or only the names given
```

`install` and `update` pick the newest version this `censoria` can run, check its SHA-256, and move the files into `--models-dir`. If a file cannot be replaced, the previous files are restored. Files you added to the directory of a model are kept.

A model you edited, or one that did not come from a package, is never replaced unless you pass `--force`. A running worker keeps the version it loaded until it restarts.

To install by hand, download `<name>-v<version>.tar.gz`, check it against `checksums.sha256`, and extract it into the models directory. `manifest.json`, in the same release, describes every package.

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
censoria classify [flags] [--recursive] <file | dir | ->...
censoria worker   [flags]
censoria models   [flags]
censoria models available
censoria models install [--force] <name>...
censoria models update  [--check] [--force] [name]...
censoria doctor   [flags]
censoria update   [--check]
censoria completions bash|zsh|fish
censoria version
censoria --version
censoria help
```

`censoria <command> -h` lists the flags of a command, and `censoria help` lists everything. Flags can also go before the command: `censoria --pretty models` is the same as `censoria models --pretty`.

### Shell Completions

`censoria completions` prints a completion script for commands, flag names, and file paths. Flag names are read from `censoria <command> -h` while you type, so they always match the installed version. Add the line for your shell:

```bash
# bash (~/.bashrc)
source <(censoria completions bash)
# zsh (~/.zshrc, after compinit)
source <(censoria completions zsh)
# fish
censoria completions fish > ~/.config/fish/completions/censoria.fish
```

### Configuration

The flag wins when both a flag and its environment variable are set.

| Flag | Environment Variable | Default | Description |
| :--- | :--- | :--- | :--- |
| `--models-dir` | `CENSORIA_MODELS_DIR` | `./models`, else `models/` next to the binary | Directory with one subdirectory per model |
| `--model` | `CENSORIA_MODEL` | the only model in `--models-dir` | Model to use; required when `--models-dir` has more than one. Repeat the flag or separate names with commas to run several models on each image |
| `--combine` | `CENSORIA_COMBINE` | `mean` | How the category scores of several models become one: `mean`, `max`, or `none` |
| `--ort-lib` | `ORT_DYLIB_PATH` | next to the `censoria` binary | Path to the ONNX Runtime shared library |
| `--max-bytes` | `CENSORIA_MAX_BYTES` | 26214400 | Max accepted input size in bytes; 0 disables the limit |
| `--concurrency` | `CENSORIA_CONCURRENCY` | CPU count | Worker requests processed at once |
| `--sessions` | `CENSORIA_SESSIONS` | 1 | ONNX Runtime sessions per model; each runs one inference at a time and adds the memory of one model |
| `--intra-threads` | `CENSORIA_INTRA_THREADS` | 0 | ONNX Runtime threads per session; 0 uses the runtime default (one per physical core). With several sessions, keep `sessions × intra-threads` close to the number of cores |
| `--shutdown-timeout-ms` | `CENSORIA_SHUTDOWN_TIMEOUT_MS` | 10000 | Worker: time running requests get to finish after `SIGINT` or `SIGTERM`; 0 waits indefinitely |
| `--pretty` | `CENSORIA_PRETTY` | false | Pretty-print CLI JSON output with 2-space indentation; ignored in worker mode |
| `--recursive` | — | false | `classify`: include the subdirectories of a directory |

Supported image formats are JPEG, PNG, and WebP. The EXIF orientation is applied before classification. Images wider or taller than 16384 pixels are rejected.

### Classify Images

```bash
censoria classify --model open-nsfw ./photo.jpg
censoria classify --model marqo-384 ./a.jpg ./b.webp ./c.png
cat ./photo.jpg | censoria classify --model open-nsfw -
```

`classify` loads the model once and prints one JSON line per file, in input order (one indented object per file with `--pretty`). Formatted for readability:

```json
{
  "file": "./photo.jpg",
  "ok": true,
  "data": {
    "model": "marqo-384",
    "nsfw_score": 0.953651,
    "category_scores": { "nsfw": 0.953651 },
    "scores": { "NSFW": 0.953651, "SFW": 0.046349 },
    "image": { "width": 862, "height": 738 },
    "timings_ms": { "decode": 8.78, "preprocess": 22.03, "wait": 0.0, "inference": 104.31, "total": 135.13 }
  }
}
```

### Classify in Batch

A directory stands for the JPEG, PNG, and WebP files inside it, found by extension and sorted by path; `--recursive` includes subdirectories. Files and directories can be mixed.

```bash
censoria classify --model open-nsfw --recursive ./inbox ./extra.jpg
```

A file that fails gets an `error` line and the other files are still processed; the exit code is 1 if any file failed. Files run one after another, because one inference already uses every core.

```bash
censoria classify --model open-nsfw ./inbox | jq -r 'select(.ok and .data.nsfw_score >= 0.7) | .file'
```

### Several Models

```bash
censoria classify --model open-nsfw,marqo-384 ./photo.jpg
censoria classify --model open-nsfw --model marqo-384 --combine max ./photo.jpg
```

With more than one model, each image is decoded once and run through every model in the order given. `data.results` has the result of each model, and `data.category_scores` combines their scores, one category at a time:

| `--combine` | `data.category_scores` and `data.nsfw_score` |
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
    "category_scores": { "nsfw": 0.074745 },
    "results": [
      {
        "model": "open-nsfw",
        "nsfw_score": 0.036631,
        "category_scores": { "nsfw": 0.036631 },
        "scores": { "nsfw": 0.036631, "sfw": 0.963369 },
        "timings_ms": { "preprocess": 1.42, "wait": 0.0, "inference": 71.42 }
      },
      {
        "model": "marqo-384",
        "nsfw_score": 0.11286,
        "category_scores": { "nsfw": 0.11286 },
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

### Categories

A model scores the categories declared in its `model.json`. The bundled models declare only `nsfw`; a model you add can declare others, such as `gore`, or several at once ([Model Spec](docs/ARCHITECTURE.md#model-spec-modeljson)).

With several models, each category combines only the models that declare it, so a gore model never changes `nsfw_score`. When no model covers `nsfw`, `nsfw_score` is `null`, not 0: nudity was not measured.

```json
{ "nsfw_score": null, "category_scores": { "gore": 0.912044 } }
```

### List Models

```bash
censoria models --models-dir ./models
```

`models` lists every subdirectory of `--models-dir` that has a `model.json`, with `name`, `valid`, `kind`, `labels`, `positive` (the labels of `nsfw`, or `null`), `categories`, `onnx_present`, and `source`. An invalid `model.json` is listed with `"valid": false` and its `error`, so `models` is also the way to check a model you added.

### Install and Update Models

```bash
censoria models install marqo-384
censoria models update
```

`install` and `update` print one JSON line per model. A model that fails gets an `error` line and the others continue; the exit code is 1 if any failed.

```json
{ "model": "marqo-384", "ok": true, "data": { "installed": true, "version": 1, "path": "models/marqo-384" } }
```

```json
{ "model": "open-nsfw", "ok": true, "data": { "updated": false, "version": 1, "latest_version": 1, "reason": "up_to_date" } }
```

See [`models available`, `install`, and `update` Fields](#models-available-install-and-update-fields).

### Persistent Worker Mode

```bash
censoria worker --concurrency 4
```

```json
{"id":"req-1","op":"classify","model":"open-nsfw","file_path":"./photo.jpg"}
{"id":"req-2","op":"classify","models":["open-nsfw","marqo-384"],"combine":"max","file_path":"./photo.jpg"}
```

The worker reads one JSON request per line from `stdin` and writes one JSON response per line to `stdout`. Models are loaded on the first request that uses them and stay loaded. Supported operations are `classify`, `models`, `version`, and `ping`; `classify` takes `file_path` or `image_base64` (standard Base64 with padding), and `model` or `models` and `combine` (defaults: `--model` and `--combine`). Requests run concurrently and responses can arrive in a different order, even with `--concurrency 1`: send a unique `id` with every request and match responses by `id`.

On `stdin` EOF the worker finishes every request already read, flushes `stdout`, and exits 0.

On the first `SIGINT` or `SIGTERM` the worker stops starting requests: queued requests, and requests read after the signal, receive `ERR_SHUTTING_DOWN`, while running requests continue for up to `--shutdown-timeout-ms`. When the time is up, or on a second `SIGINT` or `SIGTERM`, the requests still running receive `ERR_SHUTTING_DOWN`. Then the worker flushes `stdout` and exits 1 if any request received `ERR_SHUTTING_DOWN`, or 0 otherwise. Every request the worker has read gets exactly one response, and no line is cut; lines still unread in `stdin` when the worker exits get none, so treat a request without a response as not processed. On Windows, Ctrl+C, Ctrl+Break, and closing the console are handled the same way; `TerminateProcess` (Task Manager, `Child::kill`) cannot be intercepted and ends the worker at once.

See [Architecture and Protocol](docs/ARCHITECTURE.md#worker-protocol-censoria-worker) for every operation, its fields, and more examples.

### Environment Check (`doctor`)

```bash
censoria doctor
```

`doctor` loads the ONNX Runtime library and then every model in `--models-dir`, one at a time, which also checks each `sha256`. When everything loads, `data` has the fields of `version` plus:

| Field | Meaning |
| :--- | :--- |
| `runtime_path` | The ONNX Runtime library that was loaded |
| `models_dir` | The models directory |
| `models` | `name` and `categories` of every model |

Otherwise it fails with the first problem, in this order: `ERR_RUNTIME_MISSING`, `ERR_INVALID_CONFIG` (models directory missing or empty), or `ERR_MODEL_INVALID`, which names every model that did not load.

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
2. `data.nsfw_score`: the probability, between 0 and 1, that the model gives to its `nsfw` labels. Higher means more likely adult content. `null` means no model that ran covers nudity.
3. `data.category_scores`: the same reading for every category the models cover.
4. `data.scores`: the score of every label, for models with more than two labels or when you need the negative score.

Scores of different models are not comparable: a threshold chosen for one model does not carry over to another. Choose a threshold per model, or per combination of models, on images like the ones your users send. As a starting point, these are results on the test set described in [Benchmarks](docs/BENCHMARKS.md#accuracy):

| Model | Threshold | Explicit images flagged | Safe images flagged |
| :--- | ---: | ---: | ---: |
| `open-nsfw` | 0.5 | 90.5% | 10.8% |
| `open-nsfw` | 0.7 | 80.9% | 6.2% |
| `marqo-384` | 0.9 | 92.0% | 13.8% |
| mean of both | 0.6 | 95.5% | 10.8% |
| mean of both | 0.7 | 91.0% | 7.7% |
| `freepik-nsfw` | 0.65 | 100% | 3.1% |

"Mean of both" is `--model open-nsfw,marqo-384 --combine mean`. The safe images in that set are the hard cases (gym clothes, swimwear, selfies, babies), so the rate on ordinary photos is lower.

For `gore`, `ateeqq-gore` at 0.65 flags 85.9% of the images with staged wounds and blood, and 3.8% of the images without gore, most of them horror artwork.

---

## Output Reference

### `classify` Fields

| Field | Type | Description |
| :--- | :--- | :--- |
| `file` | `string` | The path as given, or `-` for stdin (CLI only) |
| `ok` | `bool` | `false` when this image failed; see `error` |
| `data.model` | `string` | Name of the model that produced the scores |
| `data.nsfw_score` | `float \| null` | `data.category_scores.nsfw`, or `null` when the model does not cover `nsfw` |
| `data.category_scores` | `object` | Score of every category of the model: the sum of the scores of its labels, in [0, 1], 6 decimals |
| `data.scores` | `object` | Score of every label, in [0, 1], 6 decimals |
| `data.image` | `object` | `width` and `height` in pixels, after the EXIF orientation |
| `data.timings_ms` | `object` | Per-stage durations in milliseconds |

### `classify` Fields with Several Models

| Field | Type | Description |
| :--- | :--- | :--- |
| `data.models` | `string[]` | Names of the models, in the order they ran |
| `data.combine` | `string` | `mean`, `max`, or `none` |
| `data.nsfw_score` | `float \| null` | `data.category_scores.nsfw`, or `null` when no model covers `nsfw`; absent with `none` |
| `data.category_scores` | `object` | Combined score of every category, from the models that declare it, 6 decimals; absent with `none` |
| `data.results` | `object[]` | One per model: `model`, `nsfw_score`, `category_scores`, `scores`, and `timings_ms` with `preprocess`, `wait`, and `inference` |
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

### `models available`, `install`, and `update` Fields

`models available` returns `data.models_dir` and `data.models[]`:

| Field | Type | Description |
| :--- | :--- | :--- |
| `name` | `string` | Name used by `install`, `update`, and `--model` |
| `version` | `int` | Newest version this `censoria` can run |
| `supported` | `bool` | `false` when every version needs a newer `censoria`; `version` is then the newest one published |
| `categories` | `object \| null` | Labels of each category; `null` when not supported |
| `license` | `string` | SPDX identifier of the model's license |
| `size` | `int` | Download size in bytes |
| `source` | `string \| null` | Origin of the model |
| `installed` | `bool` | Whether `--models-dir` has a model with this name |
| `installed_version` | `int \| null` | `null` when not installed, edited, or not from a package |

`models install` and `models update` return, per model:

| Field | Type | Description |
| :--- | :--- | :--- |
| `installed` | `bool` | `install`: whether the model was installed now |
| `updated` | `bool` | `update`: whether the model was replaced |
| `update_available` | `bool` | `update --check` only |
| `version` | `int \| null` | Installed version |
| `latest_version` | `int` | `update`: newest version this `censoria` can run |
| `previous_version` | `int \| null` | After an update |
| `new_version` | `int` | After an update |
| `path` | `string` | After an install or an update: directory of the model |
| `reason` | `string` | Why nothing changed: `up_to_date`, `newer_than_latest`, `modified` (use `--force`), or `not_published` (a model of your own) |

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
- The `gore` category was measured only on staged images (horror artwork, costumes, and simulated injuries). Its accuracy on real gore is unknown.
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
3. Test the installer offline: `sh scripts/test_install.sh ./install.sh`.
4. Open an issue or pull request describing the change and its test coverage.

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. The [bundled models](#bundled-models) keep their own licenses.

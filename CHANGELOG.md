# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.0] - 2026-12-29

### Added

- Two optional models, installed with `censoria models install`: `freepik-nsfw` (`nsfw`, for photos and drawings) and `ateeqq-gore` (the new `gore` category). Both also work with `v0.2.0`.

### Changed

- Scores are always written as plain decimals. Values below 0.00001 used to come out in scientific notation (`1e-6`), which is valid JSON but breaks text tools such as `sort -n` and `bc`.

### Removed

- `docs/BENCHMARKS.md` and the test results in the README. Results depend on the images and the hardware: choose thresholds on your own images.

## [0.2.0] - 2026-12-29

### Added

- Categories: with `"spec": 2`, `model.json` has `categories` (for example `{"nsfw": [...], "gore": [...]}`) instead of `positive`. `spec` 1 is still valid and means `nsfw` only. `v0.1.0` rejects `spec` 2 models.
- `classify` returns `category_scores`, per model and combined. With several models, each category combines only the models that declare it, so a gore model does not change `nsfw_score`. `censoria models` lists `categories`.
- `censoria models available` lists the models that can be installed, and `censoria models install <name>...` downloads the newest version this `censoria` can run, checks its SHA-256, and installs it. `censoria models update [name]...` updates the installed models, and `--check` only reports. A model you edited is only replaced with `--force`; `install` refuses it with the new `ERR_MODEL_EXISTS`.
- The `models` release has a `manifest.json` with the version, license, size, SHA-256, and `model.json` of every package.
- `censoria doctor` loads the ONNX Runtime library and every model, and names the models that fail.
- `censoria completions bash|zsh|fish` prints a shell completion script for commands, flag names, and file paths.
- `classify` accepts directories (`--recursive` for subdirectories) and classifies the JPEG, PNG, and WebP files inside them, in path order.
- Flags can go before the command: `censoria --pretty models` is the same as `censoria models --pretty`.
- `CENSORIA_PRETTY` sets `--pretty`.

### Changed

- `nsfw_score`, and `positive` in `censoria models`, are `null` for a model without the `nsfw` category. This only happens with `spec` 2 models; consumers that read them as a number or a list must handle `null`.
- `censoria update` and `install.sh` leave installed models as they are and only add a bundled model that is missing. They used to replace the bundled models. The update from `v0.1.0` still runs the old updater, so it replaces them once: copy a bundled model you edited before updating.
- `censoria models` rejects unknown arguments with `ERR_INVALID_REQUEST`. It used to ignore them.
- `censoria <command> -h` prints the flags of that command instead of the full help screen.

### Fixed

- `censoria update` ignored extra arguments and ran the update. It now rejects them before any network request.

## [0.1.0] - 2026-12-15

### Added

- CLI subcommands `classify`, `models`, and `version`, each printing structured JSON.
- `classify` for JPEG, PNG, and WebP images from files or `stdin`, with one JSON line per file, the score of every label, `nsfw_score`, image size, and per-stage timings.
- Several models per image (`--model a,b`, or `models` in the worker): one decode, the result of each model, and a combined `nsfw_score` (`--combine mean`, `max`, or `none`).
- Graceful worker shutdown: on `SIGINT` or `SIGTERM`, queued requests receive `ERR_SHUTTING_DOWN` and running ones get `--shutdown-timeout-ms` (default 10 s) to finish; a second signal stops at once. Every request read gets exactly one response.
- `--pretty` for indented CLI output, and a full help screen (`censoria --help`).
- `worker` mode: concurrent line-delimited JSON over `stdin` and `stdout` (`classify`, `models`, `version`, `ping`), with images sent as `file_path` or `image_base64`, and no network ports.
- Swappable ONNX models: a directory with `model.onnx` and `model.json` describing preprocessing (resize, crop, normalization, channel order, tensor layout) and labels, validated on load, with an optional SHA-256 check of `model.onnx`.
- Two bundled models: `open-nsfw` (BSD-2-Clause) and `marqo-384` (Apache-2.0).
- ONNX Runtime loaded at runtime from `--ort-lib`, `ORT_DYLIB_PATH`, or next to the binary; models from `--models-dir`, `./models`, or `models/` next to the binary.
- EXIF orientation applied before classification.
- Configurable limits and tuning: `--max-bytes`, `--concurrency`, `--sessions`, and `--intra-threads`.
- `install.sh` for Linux, macOS, and Termux: picks the archive for the platform, verifies its SHA-256, installs it, and keeps models added to `models/`.
- `censoria update` and `update --check`: download the latest release, verify its SHA-256, and replace the installed files, restoring them if a replacement fails.
- `version` reports the commit, build time, operating system, architecture, and release platform.
- Release archives for Linux (amd64, arm64), macOS (arm64), Windows (amd64), and Android (arm64), each with the ONNX Runtime library and the bundled models.
- Standardized error catalog (`ERR_*`) and documentation (`README.md`, `ARCHITECTURE.md`, `ERROR_CODES.md`).

[Unreleased]: https://github.com/Irithell/censoria/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/Irithell/censoria/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Irithell/censoria/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Irithell/censoria/releases/tag/v0.1.0

# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
- Standardized error catalog (`ERR_*`) and documentation (`README.md`, `ARCHITECTURE.md`, `ERROR_CODES.md`, `BENCHMARKS.md`).

[0.1.0]: https://github.com/Irithell/censoria/releases/tag/v0.1.0

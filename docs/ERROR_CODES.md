<h1 align="center">Error Codes</h1>

<p align="center">
  <a href="../README.md"><img src="https://img.shields.io/badge/README-1e1e2e?style=flat-square&logo=github&logoColor=cdd6f4" alt="README" /></a>
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/Architecture-1e1e2e?style=flat-square&logo=readthedocs&logoColor=89b4fa" alt="Architecture" /></a>
  <a href="ERROR_CODES.md"><img src="https://img.shields.io/badge/Error_Codes-f38ba8?style=flat-square&logo=data:image/svg%2bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyNCIgaGVpZ2h0PSIyNCIgdmlld0JveD0iMCAwIDI0IDI0IiBmaWxsPSJub25lIiBzdHJva2U9IiMxODE4MjUiIHN0cm9rZS13aWR0aD0iMiIgc3Ryb2tlLWxpbmVjYXA9InJvdW5kIiBzdHJva2UtbGluZWpvaW49InJvdW5kIj48cGF0aCBkPSJNMjIgMTdhMiAyIDAgMCAxLTIgMkg2LjgyOGEyIDIgMCAwIDAtMS40MTQuNTg2bC0yLjIwMiAyLjIwMkEuNzEuNzEgMCAwIDEgMiAyMS4yODZWNWEyIDIgMCAwIDEgMi0yaDE2YTIgMiAwIDAgMSAyIDJ6Ii8+PHBhdGggZD0iTTEyIDE1aC4wMSIvPjxwYXRoIGQ9Ik0xMiA3djQiLz48L3N2Zz4=" alt="Error Codes" /></a>
  <a href="BENCHMARKS.md"><img src="https://img.shields.io/badge/Benchmarks-1e1e2e?style=flat-square&logo=speedtest&logoColor=a6e3a1" alt="Benchmarks" /></a>
</p>

---

Every failure is reported as a JSON object with `ok: false` and an `error` object that has a `code` and a `message`. The `message` always starts with the code, followed by details.

```json
{
  "file": "./photo.jpg",
  "ok": false,
  "error": {
    "code": "ERR_INVALID_INPUT",
    "message": "ERR_INVALID_INPUT: ./photo.jpg is empty"
  }
}
```

In `classify`, a failing file gets its own error line and the other files are still processed; the exit code is 1 if any file failed. Errors that stop the whole command (configuration, runtime, or model) have no `file` field and exit with 1. In worker mode the failing request receives a response with `ok: false`, the same `error` object, and its `id`; a line that cannot be parsed receives a response without `id`. See [Worker Protocol](ARCHITECTURE.md#worker-protocol-censoria-worker).

---

## Table of Contents

<div align="center">

[![Error Code Reference](https://img.shields.io/badge/Error_Code_Reference-1e1e2e?style=for-the-badge&labelColor=f38ba8&color=181825)](#error-code-reference)
[![Notes on Models](https://img.shields.io/badge/Notes_on_Models-1e1e2e?style=for-the-badge&labelColor=89b4fa&color=181825)](#notes-on-models)

</div>

---

## Error Code Reference

| Code | Category | Cause | What to Check |
| :--- | :--- | :--- | :--- |
| `ERR_INVALID_CONFIG` | Configuration | Models directory missing or without models, `--model` not found, several models without `--model`, an invalid number or boolean in a `CENSORIA_*` variable, or `--concurrency` or `--sessions` set to 0 | Run `censoria models` and pass `--model` with one of the listed names. Compare the other values with the [Configuration](../README.md#configuration) table. |
| `ERR_INVALID_REQUEST` | Input | Unknown command or flag, a flag without its value, `classify` without files, an argument after `update`, a shell other than `bash`, `zsh`, or `fish` in `completions`, a model listed twice, or an unknown `--combine`. Worker: malformed JSON, a line that is not an object or is too long, unknown or missing `op`, a field of the wrong type, both or neither of `file_path` and `image_base64`, both `model` and `models`, an empty `models`, or `file_path` set to `-`. `models`: unknown subcommand, or a model that is not published, not installed (`update`), or needs a newer `censoria` | CLI: run `censoria help`. Worker: check the request against [Supported Operations](ARCHITECTURE.md#supported-operations). |
| `ERR_INVALID_INPUT` | Input | File missing, unreadable, empty, or larger than `--max-bytes`; directory unreadable or without images; `image_base64` not standard padded Base64 | Confirm the path, and that the file is not larger than `--max-bytes` (default 26214400 bytes; 0 disables the limit). |
| `ERR_DECODE_FAILED` | Input | Format not supported, corrupt image, zero width or height, or width or height above 16384 pixels | Convert the image to JPEG, PNG, or WebP. AVIF, HEIC, and GIF are not supported. |
| `ERR_MODEL_EXISTS` | Model | `censoria models install` found another version of the model, an edited one, or one that did not come from a package | Run `censoria models update` for an older version. Pass `--force` to replace the model and lose the edits. |
| `ERR_MODEL_INVALID` | Model | `model.json` missing, malformed, or failing validation; `spec` other than 1 or 2, or its labels in the wrong field (`positive` in 1, `categories` in 2); `model.onnx` missing, not loadable, or with a SHA-256 different from `sha256`; input or output name not found in the model | Run `censoria models` to read the validation error, and compare `model.json` with the [Model Spec](ARCHITECTURE.md#model-spec-modeljson). On a hash mismatch, download the model again. |
| `ERR_RUNTIME_MISSING` | Environment | The ONNX Runtime library was not found or failed to load | Place `libonnxruntime` next to the binary, or set `--ort-lib` / `ORT_DYLIB_PATH`. ONNX Runtime `1.32.0` or newer is required. |
| `ERR_SHUTTING_DOWN` | Processing | The worker received `SIGINT` or `SIGTERM` before the request started, or the request did not finish within `--shutdown-timeout-ms` | Resend the request to a running worker. To let running requests finish, raise `--shutdown-timeout-ms` (0 waits indefinitely). |
| `ERR_NETWORK` | Update | The GitHub API, `manifest.json`, or a download failed: no connection, DNS or TLS failure, proxy error, rate limit, or no published release | Check the connection and any `HTTPS_PROXY`. On a rate limit, wait the time shown or set `GITHUB_TOKEN`. Behind a TLS-inspecting proxy, set `SSL_CERT_FILE` to its PEM bundle. |
| `ERR_UPDATE_FAILED` | Update | The downloaded archive or model package did not match its SHA-256, had no entry in `checksums.sha256`, had an unexpected layout, or its files could not be written | Run the command again. On a permission error, run it as the owner of the installation directory. Files already replaced are restored when a later one fails. |
| `ERR_INFERENCE_FAILED` | Processing | ONNX Runtime failed while running the model, or the output does not have one value per label | Check that `labels` in `model.json` matches the output of the model. |

## Notes on Models

- `censoria models` never fails because of one invalid model: it lists it with `"valid": false` and its `error`, and lists the others normally. Use it to check a model before sending requests.
- The SHA-256 of `model.onnx` is checked when the model is loaded, not by `censoria models`. `censoria doctor` loads every model, so it finds a corrupted or replaced file before the first `classify` that uses it.

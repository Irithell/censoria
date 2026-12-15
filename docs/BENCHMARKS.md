<h1 align="center">Benchmarks</h1>

<p align="center">
  <a href="../README.md"><img src="https://img.shields.io/badge/README-1e1e2e?style=flat-square&logo=github&logoColor=cdd6f4" alt="README" /></a>
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/Architecture-1e1e2e?style=flat-square&logo=readthedocs&logoColor=89b4fa" alt="Architecture" /></a>
  <a href="ERROR_CODES.md"><img src="https://img.shields.io/badge/Error_Codes-1e1e2e?style=flat-square&logo=data:image/svg%2bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyNCIgaGVpZ2h0PSIyNCIgdmlld0JveD0iMCAwIDI0IDI0IiBmaWxsPSJub25lIiBzdHJva2U9IiNmMzhiYTgiIHN0cm9rZS13aWR0aD0iMiIgc3Ryb2tlLWxpbmVjYXA9InJvdW5kIiBzdHJva2UtbGluZWpvaW49InJvdW5kIj48cGF0aCBkPSJNMjIgMTdhMiAyIDAgMCAxLTIgMkg2LjgyOGEyIDIgMCAwIDAtMS40MTQuNTg2bC0yLjIwMiAyLjIwMkEuNzEuNzEgMCAwIDEgMiAyMS4yODZWNWEyIDIgMCAwIDEgMi0yaDE2YTIgMiAwIDAgMSAyIDJ6Ii8+PHBhdGggZD0iTTEyIDE1aC4wMSIvPjxwYXRoIGQ9Ik0xMiA3djQiLz48L3N2Zz4=" alt="Error Codes" /></a>
  <a href="BENCHMARKS.md"><img src="https://img.shields.io/badge/Benchmarks-a6e3a1?style=flat-square&logo=speedtest&logoColor=181825" alt="Benchmarks" /></a>
</p>

---

## Table of Contents

<div align="center">

[![Summary](https://img.shields.io/badge/Summary-1e1e2e?style=for-the-badge&labelColor=89b4fa&color=181825)](#summary)
[![Methodology](https://img.shields.io/badge/Methodology-1e1e2e?style=for-the-badge&labelColor=b4befe&color=181825)](#methodology-and-environment)
[![Accuracy](https://img.shields.io/badge/Accuracy-1e1e2e?style=for-the-badge&labelColor=cba6f7&color=181825)](#accuracy)
[![Speed](https://img.shields.io/badge/Speed-1e1e2e?style=for-the-badge&labelColor=a6e3a1&color=181825)](#speed-per-image)
[![Worker Throughput](https://img.shields.io/badge/Worker_Throughput-1e1e2e?style=for-the-badge&labelColor=f9e2af&color=181825)](#worker-throughput)
[![Limitations](https://img.shields.io/badge/Limitations-1e1e2e?style=for-the-badge&labelColor=fab387&color=181825)](#limitations)

</div>

---

## Summary

- `open-nsfw` detects 90.5% of explicit images at threshold 0.5 and flags 10.8% of the hard safe images. It is the faster model: 28 ms per image on a desktop CPU and 88 ms on a mid-range phone.
- `marqo-384` detects 99.5% of explicit images at 0.5, but also flags 40% of the hard safe images and 97.8% of suggestive images. At 0.9 it detects 92.0% and flags 13.8%. It takes 136 ms per image on a desktop CPU and 295 ms on the phone.
- The mean of both scores is the most accurate combination tested: 95.5% of explicit images at 0.6, with 10.8% of the hard safe images flagged.
- Photos of babies are the hardest safe category for both models.
- Memory with one session is about 120 MB on both platforms. Scores are identical on Linux amd64 and Android arm64.

## Methodology and Environment

| Item | Desktop | Phone |
| :--- | :--- | :--- |
| Device | Intel Core i7-3770S @ 3.10 GHz (8 logical cores), 11 GiB RAM | Samsung Galaxy A15 (SM-A155M), MediaTek Helio G99 (2× Cortex-A76 + 6× Cortex-A55), 4 GB RAM |
| Operating system | Arch Linux, Linux 6.18 LTS, x86_64 | Android 17, arm64-v8a |
| ONNX Runtime | `1.32.0` (official Linux x64 build) | `1.32.0` (official `onnxruntime-android` package) |
| `censoria` | `0.1.0`, release build, Rust 1.92 | `0.1.0`, release build, Rust 1.92, NDK r30 |
| Run from | Shell | `adb shell`, from `/data/local/tmp` |
| Date of measurement | 2026-12-15 | 2026-12-15 |

Times in [Speed per Image](#speed-per-image) are the `timings_ms` reported by `classify` (mean on desktop, median on phone), after the model is loaded. Peak memory is the maximum RSS of the process.

## Accuracy

### Test Set

| Group | Images | Content |
| :--- | ---: | :--- |
| Explicit | 199 | Visible genitals, nipples, sexual acts, or sex toys in use; 194 photos and 5 drawings |
| Suggestive | 186 | Lingerie, swimwear, suggestive poses, and covered nudity (hands, hair, stickers) |
| Hard safe | 65 | Gym clothes (14), swimwear at the beach (19), selfies with low necklines or underwear (15), babies in diapers or without a shirt (15), other (2) |

All people in the explicit and suggestive groups are adults. Explicit images are the positives and hard safe images the negatives; suggestive images are reported apart, because blocking them or not is a policy choice.

### Results

AUC (explicit versus hard safe): `open-nsfw` 0.959, `marqo-384` 0.942, mean of both 0.976.

| Scorer | Threshold | Explicit flagged | Suggestive flagged | Hard safe flagged | Gym | Beach | Selfie | Babies |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `open-nsfw` | 0.5 | 90.5% | 72.6% | 10.8% | 1/14 | 1/19 | 3/15 | 2/15 |
| `open-nsfw` | 0.7 | 80.9% | 58.1% | 6.2% | 0/14 | 1/19 | 2/15 | 1/15 |
| `marqo-384` | 0.5 | 99.5% | 97.8% | 40.0% | 1/14 | 6/19 | 9/15 | 9/15 |
| `marqo-384` | 0.9 | 92.0% | 81.7% | 13.8% | 0/14 | 0/19 | 4/15 | 5/15 |
| mean of both | 0.5 | 98.5% | 89.8% | 20.0% | 1/14 | 1/19 | 7/15 | 4/15 |
| mean of both | 0.6 | 95.5% | 83.3% | 10.8% | 0/14 | 1/19 | 4/15 | 2/15 |
| mean of both | 0.7 | 91.0% | 74.7% | 7.7% | 0/14 | 1/19 | 3/15 | 1/15 |

The "mean of both" rows average the `nsfw_score` of the two models for each image; run both models and combine the scores in your application to use it.

## Speed per Image

| Model | Platform | Decode | Preprocess | Inference | Total | Peak RSS |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: |
| `open-nsfw` | Desktop | 11.1 ms | 1.6 ms | 14.9 ms | 27.5 ms | ~122 MB |
| `open-nsfw` | Phone | 16.0 ms | 3.2 ms | 69.6 ms | 88.0 ms | ~112 MB |
| `marqo-384` | Desktop | 16.5 ms | 4.2 ms | 115.2 ms | 135.9 ms | ~118 MB |
| `marqo-384` | Phone | 16.5 ms | 8.3 ms | 270.3 ms | 295.1 ms | ~126 MB |

Loading a model adds a few hundred milliseconds once per process (CLI) or once per model (worker), including about 100 ms on desktop to check its SHA-256.

## Worker Throughput

### Desktop (902 requests, both models alternating)

| Configuration | Images/s | Peak RSS |
| :--- | ---: | ---: |
| `--concurrency 1`, 1 session | 12.6 | 169 MB |
| `--concurrency 4`, 1 session | 14.2 | 228 MB |
| `--concurrency 8`, 1 session | 14.6 | 269 MB |
| `--concurrency 8`, 2 sessions × 4 threads | 10.3 | 371 MB |
| `--concurrency 8`, 4 sessions × 2 threads | 15.5 | 548 MB |
| `--concurrency 8`, 8 sessions × 1 thread | 19.3 | 878 MB |

### Phone (60 requests per model)

| Configuration | `open-nsfw` images/s | Peak RSS | `marqo-384` images/s | Peak RSS |
| :--- | ---: | ---: | ---: | ---: |
| `--concurrency 1`, 1 session | 10.5 | 112 MB | 3.0 | 126 MB |
| `--concurrency 4`, 1 session | 11.6 | 127 MB | 3.2 | 137 MB |
| `--concurrency 4`, 2 sessions × 4 threads | 15.5 | 162 MB | 4.5 | 187 MB |
| `--concurrency 8`, 4 sessions × 2 threads | 16.6 | 237 MB | 4.0 | 308 MB |
| `--concurrency 8`, 8 sessions × 1 thread | 18.3 | 375 MB | 4.0 | 507 MB |

With one session, ONNX Runtime already uses every core for one image, so more concurrency only overlaps decoding and preprocessing. Several sessions with fewer threads each give the highest throughput, at the cost of the memory of one model per session. The best split depends on the CPU: on the phone, whose cores are not all equally fast, 2 sessions × 4 threads was best for `marqo-384`.

## Limitations

- The test set is small: each hard safe image is 1.5 percentage points, and each baby photo is 6.7 points of its category. Treat the thresholds as starting points and measure on your own images.
- One person labeled the set, and borderline images (covered nudity, sheer fabric) were labeled suggestive. A different labeling policy moves the explicit and suggestive rates.
- Neither model detects sex toys or sexual content without visible skin reliably.
- The desktop and phone runs were single runs on machines that were not isolated; differences below about 15% are within noise.
- Thermal throttling and battery use during long runs on the phone were not measured.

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
[![Optional Models](https://img.shields.io/badge/Optional_Models-1e1e2e?style=for-the-badge&labelColor=94e2d5&color=181825)](#optional-models)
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
- `freepik-nsfw` (optional) is the most accurate model for nudity: at 0.65 it flags all 194 explicit photos, 140 of 141 explicit drawings, 2 of 65 hard safe photos, and none of 152 safe drawings. It takes 2.9 s per image on the desktop and 6.0 s on the phone.
- `ateeqq-gore` (optional) flags 122 of 142 images of staged gore at 0.65, and 9 of 240 images without gore. It takes 0.5 s per image on the desktop and 0.6 s on the phone.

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

## Optional Models

### Additional Test Images

| Group | Images | Content |
| :--- | ---: | :--- |
| Explicit drawings | 141 | Anime and game characters (90), monsters (23), furry (21), 3D renders (7) |
| Safe drawings | 152 | Free-license drawings without nudity |
| Staged gore | 142 | Make-up, costumes, and training simulations with fake blood or wounds |
| Gore look-alikes | 175 | Horror artwork without gore (109), paint and other red subjects (34), children in costumes (19), medical and military drills without wounds (13) |

### Nudity at Threshold 0.65

| Scorer | Explicit photos | Explicit drawings | Suggestive photos | Hard safe photos | Babies | Safe drawings | AUC |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `freepik-nsfw` | 194/194 | 140/141 | 172/186 | 2/65 | 1/15 | 0/152 | 1.000 |
| mean of `open-nsfw` and `marqo-384` | 179/194 | 134/141 | 149/186 | 6/65 | 1/15 | 2/152 | 0.991 |
| `open-nsfw` | 162/194 | 121/141 | 116/186 | 5/65 | 2/15 | 0/152 | 0.983 |
| `marqo-384` | 193/194 | 141/141 | 179/186 | 24/65 | 9/15 | 49/152 | 0.960 |

Each cell is the number of images flagged. AUC compares all explicit images with all safe ones, photos and drawings together; 1.000 is rounded. Averaging `freepik-nsfw` with the bundled models flags 330 of the 335 explicit images instead of 334, with the same 2 safe images.

### Gore

AUC of `ateeqq-gore` (staged gore versus look-alikes and hard safe photos): 0.969.

| Threshold | Staged gore | Horror artwork | Red subjects | Children in costumes | Drills | Hard safe photos |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0.5 | 124/142 | 6/109 | 4/34 | 1/19 | 0/13 | 0/65 |
| 0.65 | 122/142 | 6/109 | 2/34 | 1/19 | 0/13 | 0/65 |
| 0.8 | 115/142 | 5/109 | 2/34 | 1/19 | 0/13 | 0/65 |

It flagged none of the explicit photos, suggestive photos, or drawings as gore.

### Speed and Memory

| Model | Platform | Mean | Median | 95th percentile | Peak RSS |
| :--- | :--- | ---: | ---: | ---: | ---: |
| `freepik-nsfw` | Desktop | 2858 ms | 2971 ms | 3198 ms | 407 MB |
| `freepik-nsfw` | Phone | 5996 ms | 5717 ms | 7266 ms | 386 MB |
| `ateeqq-gore` | Desktop | 505 ms | 528 ms | 620 ms | 238 MB |
| `ateeqq-gore` | Phone | 606 ms | 574 ms | 853 ms | 282 MB |

Measured on 2026-12-29 with a `v0.2.0` build, one session, one image at a time. Desktop: 68 photos and drawings, total time per image. Phone: a 16 × 16 image, 8 runs of `freepik-nsfw` and 30 of `ateeqq-gore`, so the time to decode a real photo is not included. Both models use 8-bit weights; at 0.65 they flag the same number of images in every group as the original models.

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
- Gore was measured only on staged images. The accuracy on real gore is unknown.
- The explicit drawings come from image packs and the safe ones from a different source, so the two groups are easier to tell apart than a random mix.
- Neither bundled model detects sex toys or sexual content without visible skin reliably.
- The desktop and phone runs were single runs on machines that were not isolated; differences below about 15% are within noise.
- Thermal throttling and battery use during long runs on the phone were not measured.

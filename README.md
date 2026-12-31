# TinyASR Studio

[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Built%20with-Rust-orange.svg)](https://www.rust-lang.org/)
[![Powered by tinyasr](https://img.shields.io/badge/Engine-tinyasr-38bdf8.svg)](https://github.com/dkaraush/tinyasr)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-22c55e.svg)](#installation)

A fast, lightweight, cross-platform **desktop GUI & CLI** for offline speech-to-text transcription powered by [**tinyasr**](https://github.com/dkaraush/tinyasr) (quantized INT4 Zipformer models, ~30–38 MiB each, **CPU-only — no GPU required**).

Paste a **YouTube / video URL** or drop a **local video/audio file**, and watch clean, punctuated subtitles stream live — then edit inline, search, merge short fragments, export to **SRT / VTT / TXT / JSON**, or open directly in **Subtitle Edit**.

---

## Features

- **Ultra-fast local CPU inference** — Powered directly by the Rust `tinyasr` library (Apache-2.0 source vendored in `vendor/tinyasr/`) with SIMD acceleration. No Python, no cloud APIs, no GPU needed.
- **75 languages & auto-detection** — Covers all 37 `tinyasr` INT4 model packs plus automatic spoken language detection via `tinylid` (~4 MB). Models download once on demand and are cached locally.
- **Video URL or Local File** — Paste a URL (`yt-dlp`) or drag & drop local media files (`mp4`, `mkv`, `webm`, `mov`, `mp3`, `wav`, `m4a`, `ogg`, `opus`, `flac`, `aac`).
- **Context hotwords** — Bias recognition toward domain terms, character names, or technical vocabulary.
- **Smart Subtitle Merge** — Automatically collapses ultra-short split fragments and fixes minor timestamp overlaps for comfortable reading.
- **Live streaming results, search & inline editing** — Filter cues instantly and click any subtitle line to edit before exporting.
- **Bilingual UI (English / Arabic)** — Instant **EN (LTR) ↔ عربي (RTL)** switching with native text rendering via WebView2 / WebKit (`tao` + `wry`).
- **Multiple exports & editor handoff** — Export **SRT** (UTF-8 BOM), **WebVTT**, **TXT**, **JSON** (with word-level timestamps), or click **Open in Subtitle Edit**.
- **Portable or standard storage** — Automatically saves config & models to OS app data directories, or next to the executable if a `portable.txt` file (or `models/` folder) is present.
- **Built-in CLI mode** — Run headless transcriptions from scripts or CI pipelines with `--cli`.

---

## Real-World CPU Benchmarks

Measured on a standard 4-thread CPU (no GPU, `Beam 4`):

| Media | Duration | Model Load | Decode Time | Speed | Output |
| :--- | :---: | :---: | :---: | :---: | :---: |
| Turkish trailer (1080p) | `1m 03s` | `0.57s` | `3.60s` | **17.6×** | 25 cues / 73 words |
| Turkish drama scene | `7m 35s` | `0.58s` | `26.75s` | **17.0×** | 136 cues / 363 words |
| Arabic talk video | `29m 32s` | `0.53s` | `145.39s` | **12.2×** | 802 cues / 2,511 words |
| Full Turkish episode | `2h 07m 25s` | `0.74s` | `311.58s` | **24.5×** | 2,482 cues / 6,960 words |

---

## Prerequisites

- **Required**: [`ffmpeg`](https://ffmpeg.org/) (used to decode audio/video to 16 kHz mono PCM).
- **Optional (for URL downloads)**: [`yt-dlp`](https://github.com/yt-dlp/yt-dlp) (and Node.js for YouTube JS extraction).
- **Optional (Windows)**: [Subtitle Edit](https://www.nikse.dk/subtitleedit) for one-click handoff.

### Quick install prerequisites

- **Windows (PowerShell)**:
  ```powershell
  winget install Gyan.FFmpeg
  winget install yt-dlp.yt-dlp
  ```
- **macOS (Homebrew)**:
  ```bash
  brew install ffmpeg yt-dlp
  ```
- **Linux (Ubuntu / Debian)**:
  ```bash
  sudo apt update && sudo apt install ffmpeg
  pip install -U yt-dlp
  ```

---

## Installation

### Option 1: Prebuilt Binaries (Recommended)
Download the latest release for your platform from the [**Releases**](https://github.com/b1mabrouk/tinyasr-studio/releases) page:
- **Windows Installer**: `TinyASR-Studio-Setup-x64.exe` (Start Menu & Desktop shortcuts, clean uninstaller, works with or without admin rights).
- **Windows Portable**: `tinyasr-studio-windows-x64.zip` (extract and run).
- **macOS (Apple Silicon)**: `tinyasr-studio-macos-arm64.tar.gz`
- **Linux (x64)**: `tinyasr-studio-linux-x64.tar.gz`

### Option 2: Build from Source

Requires Rust 1.85+ (Edition 2024).

On **Linux**, install WebView/GTK development libraries first:
```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev
```

Then build with native CPU SIMD optimizations:
```bash
git clone https://github.com/b1mabrouk/tinyasr-studio.git
cd tinyasr-studio
RUSTFLAGS="-C target-cpu=native" cargo build --release
```

The standalone binary will be created at:
- Windows: `target\release\tinyasr-studio.exe`
- macOS / Linux: `target/release/tinyasr-studio`

---

## CLI Usage

TinyASR Studio also includes a headless command-line mode:

```bash
# Auto-detect language and export SRT
tinyasr-studio --cli input.mp4 --lang auto --out subtitles.srt

# Transcribe a YouTube URL in Turkish with hotwords
tinyasr-studio --cli "https://www.youtube.com/watch?v=VIDEO_ID" \
  --lang tr --out subtitles.srt --threads 4 --beam 4 \
  --hotwords "OpenAI,Kubernetes,PyTorch"

# Export WebVTT without Smart Subtitle Merge
tinyasr-studio --cli lecture.mp3 --lang en --out lecture.vtt --no-merge
```

Supported output extensions: `.srt`, `.vtt`, `.txt`, `.json`.

---

## العربية (نظرة سريعة)

**TinyASR Studio** تطبيق سطح مكتب مفتوح المصدر مبني بلغة **Rust** للتفريغ الصوتي المحلي فائق السرعة بدون الحاجة إلى كرت شاشة (**GPU**) أو إنترنت (بعد تحميل النموذج الصغير مرة واحدة فقط بحجم ~30 MB لكل لغة).

- **يدعم رابط فيديو (YouTube وغيرها)** أو **سحب وإفلات ملف محلي**.
- **واجهة ثنائية اللغة** (الإنجليزية / العربية RTL) مع بحث وتعديل مباشر للأسطر داخل الجدول.
- **يدعم أكثر من 70 لغة** مع كشف اللغة التلقائي (`tinylid`).
- **تصدير مباشر** إلى `SRT` و`VTT` و`TXT` و`JSON` وفتح مباشر في **Subtitle Edit**.
- **دمج الأسطر القصيرة ذكياً** لجعل الترجمة مريحة للقراءة على الشاشة.

---

## Credits & License

- Speech recognition engine & quantized INT4 models: [**dkaraush/tinyasr**](https://github.com/dkaraush/tinyasr) / [**TelegramMessenger/TinyASR**](https://huggingface.co/TelegramMessenger/TinyASR) (Apache-2.0; source snapshot v10 / commit `c2e03f2` vendored in `vendor/tinyasr/` with its original `LICENSE` so builds stay lightweight without downloading 1.4 GB of model weights from upstream git).
- Voice Activity Detection: [**Silero VAD**](https://github.com/snakers4/silero-vad) (MIT)
- Desktop window & WebView: [`tao`](https://github.com/tauri-apps/tao) & [`wry`](https://github.com/tauri-apps/wry)

Licensed under the [**Apache License 2.0**](LICENSE).

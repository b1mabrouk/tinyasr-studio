# TinyASR Studio

[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Built%20with-Rust-orange.svg)](https://www.rust-lang.org/)
[![Engine](https://img.shields.io/badge/ASR-tinyasr-38bdf8.svg)](https://github.com/dkaraush/tinyasr)
[![Translation](https://img.shields.io/badge/Translate-fxtranslate%20(Firefox)-a78bfa.svg)](https://github.com/gregtatum/translations)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android-22c55e.svg)](#installation)
[![Android](https://img.shields.io/badge/Android-TinyASR%20Studio%20Mobile-3ddc84.svg)](https://github.com/b1mabrouk/tinyasr-studio-android)

A fast, lightweight, cross-platform **desktop GUI & CLI** for **offline speech-to-text, multi-engine subtitle translation, and live video playback (including borderless fullscreen)** — **CPU-only, no GPU required**.

Powered by [**tinyasr**](https://github.com/dkaraush/tinyasr) (INT4 Zipformer, ~30–38 MiB per model, 75 languages) with **3 built-in translation engines**: **Google Translate Direct** (free, zero API key), **AI / LLM** (Gemini, OpenAI, DeepSeek, Groq, plus local offline **Ollama** / **LM Studio** with context & glossary), and sentence-grouped offline [**fxtranslate**](https://github.com/gregtatum/translations) (Firefox Translations / Bergamot).

---

## What's New in v0.3.1

- **Upload / Import Existing Subtitles (`.srt` & `.vtt`)** — Load any `.srt` or `.vtt` file via the **Load SRT/VTT** button, empty-state button, or **drag & drop** (drop a subtitle file alone or together with a video in one gesture). Automatically detects subtitle language, strips basic HTML/ASS tags, syncs live over the embedded video player (including borderless fullscreen), lets you edit lines inline, translate with any of the 3 engines, and re-export.
- **CLI Subtitle Translation** — Pass an `.srt` or `.vtt` file straight to `--cli` to skip ASR and translate/convert directly.

---

## What's New in v0.3.0

- **3 Translation Engines (Dropdown Selector)**:
  1. **Google Translate Direct (Free, Zero API Key)** — Direct language pairs (e.g. `tr → ar` without English pivot), sentence-grouped for verb-final languages like Turkish, batched with automatic fallback so subtitle alignment never shifts.
  2. **AI / LLM (Context-Aware for Dramas & Series)** — OpenAI-compatible `/chat/completions` supporting **Google Gemini**, **OpenAI**, **DeepSeek**, **Groq**, **Ollama (Local Offline)**, **LM Studio (Local Offline)**, or any custom endpoint. Sends 30-cue batches with rolling prior context, optional **Context & Glossary** (names, gender, tone), and targeted retry for any skipped line IDs.
  3. **Offline `fxtranslate` (Improved with Sentence Grouping)** — Automatically merges incomplete consecutive subtitle fragments into fuller sentences before translating, preventing broken Turkish SOV clauses.
- **Windows `[WinError 448]` Untrusted Mount Point Fix** — Sanitizes child `PATH` for `yt-dlp` and `ffmpeg` (resolving/filtering NTFS junctions and unreadable entries) and passes explicit `--ffmpeg-location` and `--js-runtimes node:<path>`.
- **Safe Post-Install Launch (`runasoriginaluser`)** — Inno Setup installer now drops elevation when launching TinyASR Studio after an All-Users (`Program Files`) install.

---

## What's New in v0.2.0

- **Built-in Offline Neural Translation (`fxtranslate`)** — Translate transcripts directly on CPU into 36 target languages with zero cloud APIs.
- **Embedded Video Player with Fullscreen Subtitles** — Watch local or downloaded YouTube videos right inside the app with crisp broadcast-styled subtitles rendered **above the video even in true borderless fullscreen** (`F` or double-click). Includes:
  - Subtitle overlay modes: **Bilingual**, **Translated**, **Original**, or **Off**
  - Adjustable subtitle font size (`A-` / `A+`), playback speed (`0.75×`–`2×`), volume, scrubbing & keyboard shortcuts (`Space`, `F`, `←`/`→`, `Esc`)
  - Click any cue timestamp to jump straight to that moment in the video
  - Local loopback HTTP Byte-Range streaming server for instant seeking on large files
- **Inline Editing for Both Original & Translated Columns** — Edit any original or translated subtitle directly and export cleanly as **Original**, **Translated**, or **Bilingual** SRT / WebVTT / TXT / JSON.
- **CLI Translation Support** — `--translate <code>` and `--variant original|translated|bilingual`.

---

## Features

- **Ultra-fast local CPU inference** — Powered directly by the Rust `tinyasr` library (Apache-2.0 source vendored in `vendor/tinyasr/`) with SIMD acceleration. No Python, no cloud APIs, no GPU needed.
- **75 languages & auto-detection** — Covers all 37 `tinyasr` INT4 model packs plus automatic spoken language detection via `tinylid` (~4 MB).
- **Offline translation (`fxtranslate` / Firefox Translations)** — Auto-downloads & caches Mozilla's lightweight Bergamot models on demand with automatic pivot routing.
- **Video URL or Local File** — Paste a URL (`yt-dlp`, optional 720p MP4 download for in-app playback) or drag & drop local media files.
- **Smart Subtitle Merge** — Automatically collapses ultra-short split fragments and removes minor timestamp overlaps.
- **Bilingual UI (English / Arabic)** — Instant **EN (LTR) ↔ عربي (RTL)** switching.
- **Multiple exports & editor handoff** — **SRT** (UTF-8 BOM), **WebVTT**, **TXT**, **JSON**, and one-click **Open in Subtitle Edit**.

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

- **Required**: [`ffmpeg`](https://ffmpeg.org/)
- **Optional (for URL downloads)**: [`yt-dlp`](https://github.com/yt-dlp/yt-dlp) (and Node.js for YouTube extraction)
- **Optional (Windows)**: [Subtitle Edit](https://www.nikse.dk/subtitleedit)

```powershell
# Windows (PowerShell)
winget install Gyan.FFmpeg
winget install yt-dlp.yt-dlp
```
```bash
# macOS
brew install ffmpeg yt-dlp

# Linux (Ubuntu / Debian)
sudo apt update && sudo apt install ffmpeg
pip install -U yt-dlp
```

---

## Installation

### Option 1: Prebuilt Binaries (Recommended)
Download the latest release from [**Releases**](https://github.com/b1mabrouk/tinyasr-studio/releases):
- **Windows Installer**: `TinyASR-Studio-Setup-x64.exe` (English & Arabic wizard, Start Menu & Desktop shortcuts, clean uninstaller)
- **Windows Portable**: `tinyasr-studio-windows-x64.zip`
- **macOS (Apple Silicon)**: `tinyasr-studio-macos-arm64.tar.gz`
- **Linux (x64)**: `tinyasr-studio-linux-x64.tar.gz`
- **Android (Mobile)**: [**TinyASR Studio Mobile**](https://github.com/b1mabrouk/tinyasr-studio-android/releases/latest) — `TinyASR-Studio-Android-arm64-v8a.apk` (phones & tablets) and `TinyASR-Studio-Android-x86_64.apk` (WSA-Next / emulators)

### Option 2: Build from Source
Requires Rust 1.85+ (Edition 2024).

On **Linux**, install WebView/GTK development libraries first:
```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev
```

```bash
git clone https://github.com/b1mabrouk/tinyasr-studio.git
cd tinyasr-studio
RUSTFLAGS="-C target-cpu=native" cargo build --release
```

---

## CLI Usage

```bash
# Auto-detect language and export SRT
tinyasr-studio --cli input.mp4 --lang auto --out subtitles.srt

# Transcribe Turkish video and translate directly to Arabic (Google Translate free, default)
tinyasr-studio --cli video.mp4 --lang tr --translate ar --variant translated --out video.ar.srt

# Translate using sentence-grouped offline fxtranslate
tinyasr-studio --cli video.mp4 --lang tr --translate ar --translate-engine offline --variant translated --out video.ar.srt

# Translate using AI / LLM (Gemini API or local Ollama / LM Studio)
tinyasr-studio --cli video.mp4 --lang tr --translate ar --translate-engine ai \
  --ai-provider ollama --ai-model qwen2.5:7b \
  --ai-context "Drama dialogue, natural Arabic" --variant bilingual --out video.vtt

# Translate an existing SRT/VTT subtitle file directly (skips ASR)
tinyasr-studio --cli input.tr.srt --lang auto --translate ar --translate-engine google --variant translated --out output.ar.srt

# Export bilingual WebVTT from a YouTube URL
tinyasr-studio --cli "https://www.youtube.com/watch?v=VIDEO_ID" \
  --lang en --translate ar --variant bilingual --out video.vtt
```

---

## العربية (نظرة سريعة)

**TinyASR Studio v0.3.1** تطبيق سطح مكتب مفتوح المصدر بلغة **Rust** يجمع في برنامج واحد خفيف (بدون GPU):
- **تفريغ صوتي أوفلاين فائق السرعة** لأكثر من 70 لغة عبر `tinyasr` (~30 MB لكل نموذج).
- **رفع واستيراد ملفات الترجمة (`.srt` / `.vtt`)** عبر زر «رفع ترجمة» أو السحب والإفلات (مع الفيديو معاً أو منفرداً)، مع كشف تلقائي للغة وعرضها فوق الفيديو وملء الشاشة وتعديلها وترجمتها وإعادة تصديرها.
- **نسخة الأندرويد (الهاتف)**: متوفرة الآن عبر [**TinyASR Studio Mobile**](https://github.com/b1mabrouk/tinyasr-studio-android/releases/latest) بصيغة APK (`arm64-v8a` للهواتف و`x86_64` لـ WSA-Next).
- **3 محركات ترجمة مدمجة**:
  1. **Google Translate مباشر (مجاني وبدون مفتاح API)** مع تجميع الجمل لتحسين الترجمة التركية والعربية.
  2. **ذكاء اصطناعي AI / LLM** يدعم **Gemini / OpenAI / DeepSeek / Groq** وأيضاً **Ollama وLM Studio أوفلاين محلياً** مع سياق متتابع وقاموس أسماء.
  3. **ترجمة أوفلاين خفيفة (`fxtranslate`)** مُحسّنة بتجميع الجمل قبل الترجمة.
- **إصلاح خطأ ويندوز `[WinError 448]`** عند تحميل الروابط عبر `yt-dlp` وتنظيف `PATH` وإطلاق التطبيق بصلاحيات المستخدم العادي بعد التثبيت.
- **مشغّل فيديو مدمج مع إظهار الترجمة فوق الفيديو حتى في وضع ملء الشاشة** (مزدوج / مترجم / أصلي / إخفاء، تكبير وتصغير الخط، القفز لأي لحظة بالضغط على التوقيت).
- **واجهة ثنائية اللغة (EN / عربي RTL)** مع تعديل مباشر لكل من النص الأصلي والترجمة وتصدير `SRT / VTT / TXT / JSON` أو فتح مباشر في **Subtitle Edit**.

---

## Credits & Licenses

- Speech recognition engine & INT4 models: [**dkaraush/tinyasr**](https://github.com/dkaraush/tinyasr) / [**TelegramMessenger/TinyASR**](https://huggingface.co/TelegramMessenger/TinyASR) (Apache-2.0; source snapshot v10 / commit `c2e03f2` vendored in `vendor/tinyasr/`).
- Offline translation engine: [**fxtranslate**](https://github.com/gregtatum/translations) / [**Firefox Translations**](https://mozilla.github.io/translations/) (MPL-2.0).
- Voice Activity Detection: [**Silero VAD**](https://github.com/snakers4/silero-vad) (MIT).
- Desktop window & WebView: [`tao`](https://github.com/tauri-apps/tao) & [`wry`](https://github.com/tauri-apps/wry).

TinyASR Studio is licensed under the [**Apache License 2.0**](LICENSE).

<p align="center">
  <img src="docs/brand/banner.png" alt="SubAdd — batch soft-subtitle muxer" width="100%">
</p>

<p align="center">
  <b>Drop a season in. Get every episode back with its subtitles built in.</b><br>
  Batch soft-subtitle muxer for Windows, powered by ffmpeg.
</p>

<p align="center">
  <a href="https://github.com/hiimgyn/SubAdd/releases/latest"><img src="https://img.shields.io/github/v/release/hiimgyn/SubAdd?color=8A6BDD&label=download" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-B9A3F5" alt="Windows 10 | 11">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-7B5BD6" alt="GPL-3.0"></a>
  <a href="README.vi.md"><img src="https://img.shields.io/badge/Tiếng%20Việt-đọc-E06C8A" alt="Tiếng Việt"></a>
</p>

<p align="center">
  <img src="docs/screenshots/main-en.png" alt="SubAdd main window" width="92%">
</p>

## Why SubAdd

You have a folder of episodes and a folder of subtitles. Pairing them by hand, typing the ffmpeg
command twelve times and hoping the Vietnamese accents survive is a chore. SubAdd does it in one
drop, **without re-encoding**: video and audio are copied bit-for-bit into an MKV, and the subtitles
become selectable tracks.

## Features

| | |
|---|---|
| **Smart episode matching** | Reads `S01E05`, `1x05`, `EP05`, `E05`, `Tập 5`, `第5話` and plain trailing numbers. Falls back to A→Z order when names carry no number. Files can live in any folder, even mixed together. |
| **See the pairing first** | Every episode shows its thumbnail and the subtitles that will go into it. Untick, detach or attach a different file before anything runs. |
| **Quick preview** | Look at any frame with the subtitle burned on top, scrub with the keyboard and read the dialogue list beside it. |
| **Fix timing** | Subtitle runs early or late? Shift it in 0.1 s or 1 s steps and see the result immediately. |
| **Translate subtitles** | Create a new-language track from an existing one (a file or a track already inside the video) with Google Translate for free, or with DeepL, Google Cloud, Azure, OpenAI, Gemini, Claude or a **local AI** (Ollama, LM Studio). |
| **Lossless & fast** | Stream copy: a 700 MB episode takes seconds. Existing audio and subtitle tracks are kept. |
| **Gets the details right** | Detects language from file names (`.vi.srt`, `.eng.ass`…), fixes legacy CP1258 Vietnamese text, accepts SRT files that lost their extension, and sets the language you pick as the default track. |
| **27 video formats** | mkv, mp4, m4v, mov, avi, wmv, webm, ts, m2ts, mpg, vob, flv, rmvb, 3gp and more. Subtitles: srt, ass, ssa, vtt, sup (PGS), idx/sub (VobSub). |
| **Bilingual UI** | English and Tiếng Việt, switchable at any time. |
| **Self-updating** | Checks GitHub Releases at start-up and updates in one click. |

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/preview.png" alt="Quick preview with timing offset"><br><sub><b>Quick preview</b>: real frame, real subtitle, timing offset and dialogue list.</sub></td>
    <td width="50%"><img src="docs/screenshots/translate.png" alt="Translate subtitles"><br><sub><b>Translate</b>: free, machine translation, cloud AI or local AI.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/running.png" alt="Muxing in progress"><br><sub><b>Batch mux</b>: per-episode progress, cancel at any time.</sub></td>
    <td width="50%"><img src="docs/screenshots/done.png" alt="Finished"><br><sub><b>Done</b>: 12 episodes, zero re-encoding.</sub></td>
  </tr>
</table>

## Install

1. Download from [**Releases**](https://github.com/hiimgyn/SubAdd/releases/latest):
   - `SubAdd_x.y.z_x64-setup.exe`: installer, **ffmpeg included**: install for yourself only (no admin rights) or for all users in Program Files, **or**
   - `subadd-gui.exe`: portable, just run it.
   - `subadd.exe`: command-line version (optional).
2. Run it. The installer already ships ffmpeg. **Portable exe without ffmpeg?** SubAdd offers to download it for you (~120 MB, ffmpeg 9.1 by gyan.dev,
   pinned and SHA-256 verified) into `%LOCALAPPDATA%\SubAdd\ffmpeg`. The CLI does the same
   automatically. Already have ffmpeg on `PATH` or next to the exe? It is used as is.

Requires Windows 10/11 with WebView2 (already present on Windows 11 and up-to-date Windows 10).

## How to use

1. **Drop** your video folder and subtitle folder onto the window (or click **Add**). Dropping
   them onto the SubAdd icon works too.
2. **Check** the pairing. Click the eye icon to preview, the timer to shift timing, the
   <kbd>文A</kbd> icon to translate.
3. Press **Start**. Results go to a `subbed` folder next to each video, or to any folder you choose.

## Translation services

| Service | Key | Notes |
|---|---|---|
| Google Translate | not needed | Free, unofficial endpoint, may be rate-limited. |
| DeepL | [DeepL API](https://www.deepl.com/your-account/keys) | Free and Pro keys both work. |
| Google Cloud Translation | [API key](https://console.cloud.google.com/apis/credentials) | |
| Microsoft Azure Translator | key + region | |
| OpenAI | [API key](https://platform.openai.com/api-keys) | Any OpenAI-compatible endpoint. |
| Google Gemini | [API key](https://aistudio.google.com/apikey) | |
| Anthropic Claude | [API key](https://platform.claude.com/settings/keys) | Or no key at all after `ant auth login`. |
| Local AI | not needed | Ollama (`http://localhost:11434/v1`) or LM Studio (`http://localhost:1234/v1`). Nothing leaves your PC. |

API keys are stored in **Windows Credential Manager**. They are never written to settings files,
never passed on a command line and never shown again in the UI.

## Command line

```text
subadd <folder/file…> [-o out_dir] [-l vie] [-r] [--overwrite] [--no-default] [--dry-run]
       [--translate eng [--provider google|deepl|google_cloud|azure|openai|gemini|claude|local]]
```

```powershell
# See how episodes will be paired, without writing anything
subadd "D:\Show" "D:\Show\Subs" --dry-run

# Mux, then also add an English track translated by a local model
subadd "D:\Show" -l vie --translate eng --provider local

# Store an API key (read from stdin, never from arguments)
"sk-..." | subadd --set-key openai
```

Run `subadd --help` for the full list of options and environment variables.

## Build from source

```powershell
# Rust 1.85+ (edition 2024), Node.js 18+
cargo test --workspace                       # library, CLI, end-to-end tests (needs ffmpeg)
cargo build --release -p subadd              # CLI  -> target\release\subadd.exe
npx @tauri-apps/cli@2 build --config src-tauri/tauri.bundle.json
                                             # GUI  -> target\release\subadd-gui.exe + installer (with ffmpeg)
```

The UI is plain HTML/CSS/JS in `ui/`. Open `ui/index.html` through any static server to work on it
with a mock backend, no Rust build needed.

## License

[GPL-3.0](LICENSE) © hiimgyn. Icons: [Lucide](https://lucide.dev) (ISC).
The installer bundles [FFmpeg](https://ffmpeg.org) 9.1 (GPL-3.0, build and source: [gyan.dev](https://www.gyan.dev/ffmpeg/builds/)).

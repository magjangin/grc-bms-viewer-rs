[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> This is a translation of the Korean README.

# grc-bms-viewer-rs

A standalone bundle viewer for **GUNVOLT RECORDS Cychronicle** that extracts BMS, cover art and audio.
It is a port of `grc-bms-viewer` (built with C#/.NET 10 + Avalonia) to **Tauri v2 + Rust + React**.

## Features
- Scans `StreamingAssets\aa\StandaloneWindows64\*.bundle` and `DataAddon\**\*.bundle` (including subfolders) in parallel.
- Finds `TextAsset` (`allNoteData` charts / `bpmMap` music data), `Texture2D` (`ArtWork_<ID>`) and `AudioClip` (`PCD_RHYTHM_<ID>`) and groups them by song. Difficulties are split by the suffixes `_EASY`, `_NORMAL`, `_HARD`, `_EXPART` and `_EXPERT`.
- Reads FairyNoteData JSON charts and computes BPM changes, long notes, flicks and the 8 lanes (`L0..L3`, `R0..R3`).
- Converts charts back to `.bms` in the `#BMSEDITER_PROFILE gunvolt` format.
- Supports song search and filters (`전체` (All) / `기본 곡` (Base songs) / `DataAddon` / `음원 있음` (Has audio) / `커버 있음` (Has cover)), per-difficulty BMS preview, copy and save, and viewing the original JSON.
- Extracts all checked songs at once. You can choose the audio format (`ogg` / `mp3` / `wav` / `flac`) and what to include: `커버 PNG` (cover PNG), `전 난이도 BMS` (BMS for all difficulties), `info.json`, `음원 태그·커버 임베딩` (audio tags and embedded cover art), and `한 폴더에 평탄 저장` (save flat into one folder).

## BMS Conversion Format
- `#BMSEDITER_PROFILE gunvolt`
- Channels: left 3 lanes `16`, `11`, `12` / right 3 lanes `14`, `15`, `18` (`13` is not used)
- `#WAV01 tap.wav`, `#WAV02 hold_start.wav`, `#WAV03 flick.wav`, `#WAV19 hold_end.wav`
- BPM changes on channel `08` (`#BPM01`..`#BPMFF`)
- Notes are placed at 192 ticks per measure, then reduced by the greatest common divisor.

## Tech Stack
- Tauri 2 (`tauri-plugin-dialog`)
- Rust: `rayon`, `lz4_flex`, `lzma-rs`, `texture2ddecoder`, `png`, `lofty`
- React 19 + TypeScript + Vite

UnityFS bundles (LZ4/LZMA/uncompressed), SerializedFile and TypeTree are read directly in Rust code, with no external tools.

## Requirements
- Windows
- Node.js and npm
- Rust toolchain (`cargo`) and a Tauri v2 build environment
- FFmpeg: used for audio conversion. The app looks for `C:\ffmpeg\bin\ffmpeg.exe` or an `ffmpeg.exe` on `PATH`.
- Game installation folder: the app checks the default paths first; if it finds none, pick the folder in the app.

## Build & Run
```powershell
npm install
npx tauri dev                 # Run in development mode
npx tauri build --no-bundle   # Build a single Release executable
```
The executable is created at `src-tauri\target\release\grc-bms-viewer-rs.exe`.

## Tests
```powershell
cd src-tauri
cargo test --release -- --nocapture
```
If the game folder is not found, the tests against the real game folder are skipped.

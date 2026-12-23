[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> This is a translation of the Korean README.

# grc-bms-viewer-rs

A standalone bundle viewer for **GUNVOLT RECORDS Cychronicle** that extracts BMS, cover art and audio.
It is a port of `grc-bms-viewer` (built with C#/.NET 10 + Avalonia) to **Tauri v2 + Rust + React**.

## Features
- Song list: jackets on the left like the in-game list, with song titles; search by title or ID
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

## BMS Output Rules
- **Offset:** The `startSample` of the first `bpmMap` entry (48 kHz sample clock) is taken as the audio time of measure 0. Notes before it are extrapolated with the first BPM (no longer clamped onto measure 0). Calling that time `T0` seconds, `#BMSEDITER_OFFSET <-T0×1000>` (ms, up to 4 decimals, omitted when 0) is written right below `#BMSEDITER_PROFILE`. The editor treats chart time = audio time + ms/1000, so chart time − audio time is the same for every note. If notes come before measure 0, whole lead-in measures are added and folded into the offset.
- **Collisions:** events that land on the same channel and slot are never overwritten. Only a measure line that collides, or whose positions 192 divisions would round, is refined to 384 or 768 divisions; if they still collide at 768 (simultaneous notes, hold end = next hold start), the hold end marker stays in place and the other event moves to a free slot 1/768 measure away. Only when no slot is free are events merged, and the count is shown as a warning.
- **BPM table:** values equal to 1e-6 are merged and written as `#BPM01`..`#BPMFF` (255 entries). Changes that do not fit are counted in a warning.
- **Warnings and errors:** conversion warnings (merged collisions, BPM table overflow, skipped invalid BPMs) appear in the yellow box on the BMS tab and in the export log; file-write and audio-tag embedding warnings appear in the export log; charts that failed to load appear in a red box and the status bar with the reason.
- **Header and input safety:** newlines and control characters in `#TITLE` are replaced with spaces, and non-finite (`NaN`/`Infinity`) or non-positive BPM values fall back to `120`.
- **File names:** forbidden characters (`<>:"/\|?*`) and control characters become `_`, names are cut to 120 characters and trailing spaces/dots are removed. `CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `COM1`–`COM9` and `LPT1`–`LPT9` (any case, with or without extension) get a `_`, and duplicate names within one export get a number.

## Known Limitations
- The top-level `Offset` and `StartSample` fields of the music data are not applied because their meaning is unconfirmed. The notes' `perfectSample` clock is assumed to match the audio; sync has not been verified against the actual game audio.
- Sub-lanes 2 and 3 both map to channel `12`, so two notes at the same time are written as two notes 1/768 measure apart (about 2.6 ms at 120 BPM).
- If there are more than 255 distinct BPM values, the extra changes are not written; only a warning is shown.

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
npm run build                 # Frontend type check (tsc) + production build
cd src-tauri
cargo test --release -- --nocapture
cargo clippy --all-targets    # Rust lint check (optional)
```
If the game folder is not found, the tests against the real game folder are skipped.

[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# grc-bms-viewer-rs

**GUNVOLT RECORDS Cychronicle** 전용 독립 번들 BMS · 커버 · 음원 추출 뷰어입니다.
C#/.NET 10 + Avalonia로 만든 `grc-bms-viewer`를 **Tauri v2 + Rust + React**로 옮긴 버전입니다.

## 주요 기능
- `StreamingAssets\aa\StandaloneWindows64\*.bundle`과 `DataAddon\**\*.bundle`(하위 폴더 포함)을 병렬로 스캔합니다.
- `TextAsset`(`allNoteData` 차트 / `bpmMap` 음악 데이터), `Texture2D`(`ArtWork_<ID>`), `AudioClip`(`PCD_RHYTHM_<ID>`)을 찾아 곡별로 묶습니다. 접미사 `_EASY`, `_NORMAL`, `_HARD`, `_EXPART`, `_EXPERT`로 난이도를 나눕니다.
- FairyNoteData JSON 차트를 읽어 BPM 변화, 롱노트, 플릭, 8레인(`L0..L3`, `R0..R3`)을 계산합니다.
- 차트를 `#BMSEDITER_PROFILE gunvolt` 규격의 `.bms`로 되돌립니다.
- 곡 검색·필터(`전체` / `기본 곡` / `DataAddon` / `음원 있음` / `커버 있음`), 난이도별 BMS 미리보기·복사·저장, 원문 JSON 보기를 지원합니다.
- 체크한 곡을 한 번에 추출합니다. 음원 형식(`ogg` / `mp3` / `wav` / `flac`)과 포함 항목(커버 PNG, 전 난이도 BMS, `info.json`, 음원 태그·커버 임베딩, 한 폴더에 평탄 저장)을 고를 수 있습니다.

## BMS 변환 규격
- `#BMSEDITER_PROFILE gunvolt`
- 채널: 왼쪽 3레인 `16`, `11`, `12` / 오른쪽 3레인 `14`, `15`, `18` (`13`은 쓰지 않음)
- `#WAV01 tap.wav`, `#WAV02 hold_start.wav`, `#WAV03 flick.wav`, `#WAV19 hold_end.wav`
- BPM 변경은 채널 `08` (`#BPM01`..`#BPMFF`)
- 마디당 192틱으로 배치한 뒤 최대공약수로 줄입니다.

## 기술 스택
- Tauri 2 (`tauri-plugin-dialog`)
- Rust: `rayon`, `lz4_flex`, `lzma-rs`, `texture2ddecoder`, `png`, `lofty`
- React 19 + TypeScript + Vite

UnityFS 번들(LZ4/LZMA/비압축), SerializedFile, TypeTree는 외부 도구 없이 Rust 코드로 직접 읽습니다.

## 준비물
- Windows
- Node.js와 npm
- Rust 툴체인(`cargo`)과 Tauri v2 빌드 환경
- FFmpeg: 음원 변환에 씁니다. `C:\ffmpeg\bin\ffmpeg.exe` 또는 `PATH`에 있는 `ffmpeg.exe`를 찾습니다.
- 게임 설치 폴더: 앱이 기본 경로를 먼저 찾아보고, 없으면 앱에서 직접 고르면 됩니다.

## 빌드 및 실행
```powershell
npm install
npx tauri dev                 # 개발 모드로 실행
npx tauri build --no-bundle   # Release 단일 실행 파일 만들기
```
실행 파일은 `src-tauri\target\release\grc-bms-viewer-rs.exe`에 만들어집니다.

## 테스트
```powershell
cd src-tauri
cargo test --release -- --nocapture
```
게임 폴더를 찾지 못하면 실제 게임 폴더 테스트는 건너뜁니다.

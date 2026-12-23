[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# grc-bms-viewer-rs

**GUNVOLT RECORDS Cychronicle** 전용 독립 번들 BMS · 커버 · 음원 추출 뷰어입니다.
C#/.NET 10 + Avalonia로 만든 `grc-bms-viewer`를 **Tauri v2 + Rust + React**로 옮긴 버전입니다.

## 주요 기능
- 곡 목록: 게임 화면처럼 맨 왼쪽에 자켓이 보이고 곡 제목(한국어)으로 보여 주며, 제목·ID로 검색됩니다.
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

## BMS 출력 규칙
- **오프셋:** 첫 `bpmMap` 항목의 `startSample`(48 kHz 샘플 시계)을 마디 0의 음원 시각으로 봅니다. 그보다 앞선 노트는 첫 BPM으로 거슬러 계산합니다(예전처럼 마디 0으로 잘라 붙이지 않음). 이 시각을 `T0`초라 하면 `#BMSEDITER_PROFILE` 바로 아래에 `#BMSEDITER_OFFSET <-T0×1000>`(ms, 최대 소수 4자리, 0이면 생략)을 씁니다. 에디터 기준으로 차트 시간 = 음원 시간 + ms/1000이므로 모든 노트에서 차트 시간 − 음원 시간이 같은 값이 됩니다. 마디 0보다 앞선 노트가 있으면 정수 마디만큼 리드인을 붙이고 오프셋에 반영합니다.
- **겹침 처리:** 같은 채널·같은 칸에 이벤트가 겹쳐도 덮어쓰지 않습니다. 겹치거나 192 분할로는 위치가 반올림되는 마디 줄만 384 → 768 분할로 세분화하고, 768에서도 겹치면(동시 노트, 홀드 끝 = 다음 홀드 시작) 홀드 끝 마커는 제자리에 두고 다른 이벤트를 1/768 마디 옆 빈 칸으로 옮깁니다. 그래도 자리가 없을 때만 합치고 개수를 경고로 알립니다.
- **BPM 테이블:** 1e-6 단위로 같은 값을 묶어 `#BPM01`..`#BPMFF`(255개)까지 씁니다. 넘치는 변경은 출력하지 못한 개수를 경고로 알립니다.
- **경고·오류 표시:** 변환 경고(겹침 병합, BPM 테이블 초과, 유효하지 않은 BPM 건너뜀)는 BMS 탭의 노란 상자와 추출 로그에, 파일 쓰기·음원 태그 임베딩 실패 경고는 추출 로그에, 읽지 못한 차트는 빨간 상자와 상태 표시줄에 사유와 함께 나타납니다.
- **헤더·입력 안전 처리:** `#TITLE`의 줄바꿈·제어 문자는 공백으로 바꾸고, 비유한(`NaN`/`Infinity`) 또는 0 이하 BPM은 `120`으로 안전 처리합니다.
- **파일 이름:** 금지 문자(`<>:"/\|?*`)와 제어 문자는 `_`로 바꾸고, 120자로 자른 뒤 끝의 공백·마침표를 지웁니다. `CON`·`PRN`·`AUX`·`NUL`·`CONIN$`·`CONOUT$`·`COM1`–`COM9`·`LPT1`–`LPT9`(대소문자·확장자 무관)에는 `_`를 붙이고, 한 번의 추출 안에서 겹치는 이름에는 번호를 붙입니다.

## 알려진 한계
- 음악 데이터 최상위의 `Offset`·`StartSample` 필드는 의미가 확인되지 않아 적용하지 않습니다. 노트의 `perfectSample` 시계가 음원과 같다고 가정하며, 실제 게임 음원으로 싱크를 검증하지 못했습니다.
- 서브레인 2·3은 모두 채널 `12`로 모이므로, 같은 시각의 두 노트는 1/768 마디(120 BPM에서 약 2.6 ms) 어긋난 두 노트로 출력됩니다.
- BPM 종류가 255개를 넘으면 초과분 변경은 출력되지 않고 경고만 표시됩니다.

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
npm run build                 # 프론트엔드 타입 검사(tsc) + 프로덕션 빌드
cd src-tauri
cargo test --release -- --nocapture
cargo clippy --all-targets    # Rust 정적 점검 (선택)
```
게임 폴더를 찾지 못하면 실제 게임 폴더 테스트는 건너뜁니다.

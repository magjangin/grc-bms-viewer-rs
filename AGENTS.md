# grc-bms-viewer-rs (`AGENTS.md`)

**GUNVOLT RECORDS Cychronicle (GRC)** 전용 독립 번들 BMS · 커버 · 음원 뷰어 및 추출기 (**Tauri v2 + Rust + React 19 + TypeScript**).
기존 C#/.NET 10 + Avalonia 프로젝트(`H:\source\repos\grc-bms-viewer`)의 100% Rust/Tauri 이식판이다.

## 대상 게임 및 스캔 경로
- **대상 게임:** GUNVOLT RECORDS Cychronicle (Steam App ID `2585040`, Build `13530823`, LastUpdated `2025-11-13`, `AutoUpdateBehavior=0` 미고정; Unity, Addressables `UnityFS` 번들)
- **기본 탐색 경로:** `H:\GUNVOLT RECORDS Cychronicle hwa` (존재 시 우선) → `H:\steam\steamapps\common\GUNVOLT RECORDS Cychronicle`
- **스캔 대상:**
  - `GUNVOLT_RECORDS_Cychronicle_Data\StreamingAssets\aa\StandaloneWindows64\*.bundle`
  - `DataAddon\**\*.bundle` (재귀 스캔)

## 아키텍처 및 핵심 모듈
- **Rust 백엔드 (`src-tauri/src/`):**
  - `unity_bundle.rs`: 순수 Rust UnityFS(LZ4/LZMA/비압축) 파서 + TypeTree 디코더. 인덱싱 시 `open_assets_only`와 `read_object_name`으로 `.resS`/`.resource` 압축 해제와 전체 필드 파싱을 생략한다. 헤더/블록/엔트리/SerializedFile 오프셋 오버플로 검사, `info_at_end` 블록 경계(`blocks_end`)·비압축 블록 직접 복사, LZMA 5바이트 props 및 1 GiB 상한, 빈 `source_path` 무시, 음수 `string`/`TypelessData`/`Array` 길이 거부, 일반 `Array` 길이 남은 바이트 사전 검증(`check_count`), TypeTree 중첩 깊이(128)·0바이트 배열 요소 반복 가드를 포함한다.
  - `bundle_scanner.rs`: `rayon` 병렬 스캔으로 `TextAsset`(`"allNoteData"` 차트 / `"bpmMap"` 음악 데이터, 앞 512바이트 탐색), `Texture2D`(`ArtWork_<ID>`, `_Local` 제거, `_FULL` 폴백), `AudioClip`(`PCD_RHYTHM_<ID>`)을 인덱싱한다. 접미사 `_EASY`, `_NORMAL`, `_HARD`, `_EXPART`, `_EXPERT`로 곡 ID와 난이도를 분리한다(무할당 `strip_suffix_ascii_ci` 재사용). 다중바이트 UTF-8 에셋명 안전 슬라이싱, 재귀 깊이 제한(16), 디렉터리별 정렬, 동일 번들 차트·음악 데이터 단일 오픈, `read_object_name` 선 필터링으로 비대상 `TextAsset` 본문 역직렬화 생략, 별도 음악 데이터 번들 읽기 실패 `stderr` 경고를 포함한다.
  - `grc_parser.rs`: GRC FairyNoteData JSON 파서 (`48000 Hz` 샘플 시계, `i64` 샘플 인덱스, `bpmMap` 유한 양수 BPM 필터·변속 누적 마디 계산, `connectNodeDataArray` 롱노트, `slideEndFlickDirection != 9` 플릭, 8레인 `L0..L3, R0..R3`, 단일 패스 UTF-8 경계 미리보기 절단).
  - `bms_exporter.rs`: `#BMSEDITER_PROFILE gunvolt` 규격 `.bms` 역변환 (`192` 틱/마디 GCD 축약, 좌 3레인 `16, 11, 12` / 우 3레인 `14, 15, 18`, 13번 미사용, `#WAV01 tap.wav` / `#WAV02 hold_start.wav` / `#WAV03 flick.wav` / `#WAV19 hold_end.wav`, `#BPM01..#BPMFF` 변속 채널 `08`). 첫 `bpmMap` `startSample`을 마디 0으로 보고 `#BMSEDITER_OFFSET`을 쓰며(첫 BPM 이전 노트는 리드인 마디), 칸 충돌 시 384/768 세분화·1/768 이웃 칸 배치로 서브레인 동시 노트와 홀드 끝 마커를 보존한다. `#TITLE` 개행·제어 문자 치환, 비유한(`NaN`/`Infinity`)/0 이하 BPM 폴백 및 경고, `EventGrid::locate` 마디 상한 클램프를 포함한다.
  - `media_exporter.rs`: `texture2ddecoder` + `png` 커버 디코딩(상하 반전 PNG, 최대 `16384×16384` 제한·`checked_mul`·`try_reserve_exact`), `AudioClip` FSB5 추출(`m_Resource` + `m_AudioData` 폴백) → FFmpeg 변환(`ogg`/`mp3`/`wav`/`flac`, `OsString` 경로 결합, 포맷별 실패 시 기저장 파일 유지 및 경고 기록) + `lofty` 태그/커버 임베딩(비-WAV 태그 임베딩 또는 커버 저장이 필요할 때만 디코딩), `preferred_asset` 지정 시 `read_object_name` 선 필터링, 파일 쓰기·태그 실패 경고 보고, Windows 예약 장치명(`CONIN$`/`CONOUT$` 포함) 치환, 평탄 저장 시 공유 출력 폴더 삭제 방지, `rayon` 병렬 일괄 추출.
  - `lib.rs`: Tauri IPC 커맨드(`get_default_paths`, `load_library`, `load_song_detail`, `export_songs`, `save_text_file`, `open_folder`) 및 단위/실측 통합 테스트. 뮤텍스 포이즈닝 에러 반환, 빈 출력/저장 경로 차단 및 `trim()`, `open_folder` 디렉터리 검사, `export_songs` 중복 ID 제거를 포함한다.
- **React 프론트엔드 (`src/`):**
  - 다크 모드 2분할 UI (Vite dev port `1424`, identifier `com.hwayoungwang.grc-bms-viewer-rs`, productName `GRC BMS Viewer RS`).
  - 게임 폴더 선택/스캔, 검색·필터(`전체`/`기본 곡`/`DataAddon`/`음원 있음`/`커버 있음`), 체크박스 일괄 추출, 난이도별 BMS/원문 JSON 뷰어, 복사·단일 `.bms` 저장, 추출 설정 및 결과 로그.
  - 스캔 시퀀스 가드(`scanSeqRef`), 재스캔 시 상세 뷰 갱신 키(`detailRefreshKey`), 마운트 취소 플래그(React StrictMode 대응), 곡 전환 시 상세 상태 초기화, 원문 JSON 탭 로딩/빈 상태 처리, 폴더 다이얼로그 예외 처리를 포함한다.

## 빌드 · 테스트 · 패키징 명령
```powershell
Set-Location "H:\source\repos\grc-bms-viewer-rs"

# 프론트엔드 타입 검사 및 빌드
npm install
npx tsc --noEmit
npm run build

# Rust 단위 테스트 + 실제 게임 폴더 실측 검증 + 정적 점검
Set-Location "H:\source\repos\grc-bms-viewer-rs\src-tauri"
cargo test --release -- --nocapture
cargo clippy --all-targets

# Release 단일 .exe 패키징
Set-Location "H:\source\repos\grc-bms-viewer-rs"
npx tauri build --no-bundle
```
- **빌드 산출물 경로:** `H:\source\repos\grc-bms-viewer-rs\src-tauri\target\release\grc-bms-viewer-rs.exe` (이전 `2026-12-16` 패키징 기준 `11,961,856 bytes` / `11.41 MB`)

## 실측 검증 결과 (2026-12-20)
- 대상 경로: `H:\GUNVOLT RECORDS Cychronicle hwa`
- 번들 404개 병렬 스캔 → **73곡** (Addon 0곡), **244개 차트**, 커버 **54곡**, 음원 **43곡** (콜드 캐시 `20,700 ms` / 웜 캐시 `201 ms`)
- 샘플 검증(`GV1_001` / `GV1_001_EASY`): BPM 150, 노트 106(탭 90, 홀드 16, 플릭 0), BMS `1,274 bytes`, 커버 PNG `393,262 bytes`, 오디오 FSB5 `3,446,752 bytes` (`37 ms`)
- 컴파일 경고 0개, `cargo test --release` 17/17 통과, `npm run build` 통과 (`cargo clippy --all-targets` 오류 0건; 기존 스타일 경고 유지).

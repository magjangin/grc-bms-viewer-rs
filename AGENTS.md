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
  - `unity_bundle.rs`: 순수 Rust UnityFS(LZ4/LZMA/비압축) 파서 + TypeTree 디코더. 인덱싱 시 `open_assets_only`와 `read_object_name`으로 `.resS`/`.resource` 압축 해제와 전체 필드 파싱을 생략한다. 헤더/블록/엔트리/SerializedFile 오프셋 오버플로 검사, `info_at_end` 블록 경계(`blocks_end`)·비압축 블록 직접 복사, LZMA 5바이트 props 및 1 GiB 상한, 빈 `source_path` 무시, 음수 `string`/`TypelessData`/`Array` 길이 거부, 음수 오브젝트 `type_id` 거부, 일반 `Array` 길이 남은 바이트 사전 검증(`check_count`), `BinReader::align4` 포화 덧셈, TypeTree 중첩 깊이(128)·0바이트 배열 요소 반복 가드를 포함한다.
  - `bundle_scanner.rs`: `rayon` 병렬 스캔으로 `TextAsset`(`"allNoteData"` 차트 / `"bpmMap"` 음악 데이터, 앞 512바이트 바이트 슬라이스 검색 `contains_bytes`), `Texture2D`(`ArtWork_<ID>`, `_Local` 제거, `_FULL` 폴백), `AudioClip`(`PCD_RHYTHM_<ID>`)을 인덱싱한다. 접미사 `_EASY`, `_NORMAL`, `_HARD`, `_EXPART`, `_EXPERT`로 곡 ID와 난이도를 분리한다(무할당 `strip_suffix_ascii_ci` 재사용). 다중바이트 UTF-8 에셋명 안전 슬라이싱, 재귀 깊이 제한(16), 디렉터리별 정렬, 상세 로드 시 동일 번들 차트·음악 데이터 단일 오픈 및 `read_object_name` 선 필터링으로 비대상 `TextAsset` 본문 역직렬화 생략, 별도 음악 데이터 번들 읽기 실패 `stderr` 경고를 포함한다.
  - `grc_parser.rs`: GRC FairyNoteData JSON 파서 (`48000 Hz` 샘플 시계, `i64` 샘플 인덱스, `bpmMap` 유한 양수 BPM 필터·변속 누적 마디 계산 및 비유한수 가드, `connectNodeDataArray` 롱노트, `slideEndFlickDirection != 9` 플릭, 8레인 `L0..L3, R0..R3`, 단일 패스 UTF-8 경계 미리보기 절단).
  - `bms_exporter.rs`: `#BMSEDITER_PROFILE gunvolt` 규격 `.bms` 역변환 (`768` 틱/마디 GCD 축약, 좌 3레인 `16, 11, 12` / 우 3레인 `14, 15, 18`, 13번 미사용, `#WAV01 tap.wav` / `#WAV02 hold_start.wav` / `#WAV03 flick.wav` / `#WAV19 hold_end.wav`, `#BPM01..#BPMFF` 변속 채널 `08`). 첫 `bpmMap` `startSample`을 마디 0으로 보고 `#BMSEDITER_OFFSET`을 쓰며(첫 BPM 이전 노트는 리드인 마디), 칸 충돌 시 1/768 이웃 칸 배치로 서브레인 동시 노트와 홀드 끝 마커를 보존한다. `#TITLE` 개행·제어 문자 치환, 비유한(`NaN`/`Infinity`)/0 이하 BPM 폴백 및 `BpmTable::id_of` 방어 가드, `EventGrid::locate` 마디 상한 클램프를 포함한다.
  - `media_exporter.rs`: `texture2ddecoder` + `png` 커버 디코딩(상하 반전 PNG, 최대 `16384×16384` 제한·`checked_mul`·`try_reserve_exact`), `AudioClip` FSB5 추출(`m_Resource` + `m_AudioData` 폴백) → FFmpeg 변환(`ogg`/`mp3`/`wav`/`flac`, 120초 타임아웃 `ffmpeg_runner::convert`, `OsString` 경로 결합, 포맷별 실패 시 기저장 파일 유지 및 경고 기록, `TempFileGuard`로 임시 FSB 정리) + `lofty` 태그/커버 임베딩(비-WAV 태그 임베딩 또는 커버 저장이 필요할 때만 디코딩), `preferred_asset` 지정 시 `read_object_name` 선 필터링, 커버 PNG·`.bms`·`info.json` 동일 디렉터리 임시 파일 원자적 교체(`write_file_atomic`), 파일 쓰기·태그 실패 경고 보고, Windows 예약 장치명(`CONIN$`/`CONOUT$` 포함) 치환, 평탄 저장 시 공유 출력 폴더 삭제 방지, `rayon` 병렬 일괄 추출.
  - `lib.rs`: Tauri IPC 커맨드(`get_default_paths`, `load_library`, `load_song_detail`, `export_songs`, `save_text_file`, `open_folder`) 및 단위/실측 통합 테스트. 뮤텍스 포이즈닝 에러 반환, 빈 출력/저장 경로 차단 및 `trim()`, `save_text_file` 디렉터리 차단 및 원자적 교체(`write_file_atomic`), `open_folder` 디렉터리 검사, `export_songs` 중복 ID 제거를 포함한다.
- **React 프론트엔드 (`src/`):**
  - 다크 모드 2분할 UI (Vite dev port `1424`, identifier `com.hwayoungwang.grc-bms-viewer-rs`, productName `GRC BMS Viewer RS`).
  - 게임 폴더 선택/스캔, 검색·필터(`전체`/`기본 곡`/`DataAddon`/`음원 있음`/`커버 있음`), 체크박스 일괄 추출, 난이도별 BMS/원문 JSON 뷰어, 복사·단일 `.bms` 저장, 추출 설정 및 결과 로그.
  - 스캔 시퀀스 가드(`scanSeqRef`), 재스캔 시 상세 뷰 갱신 키(`detailRefreshKey`), 마운트 취소 플래그(React StrictMode 대응), 곡 전환 시 상세 상태 초기화, 원문 JSON 탭 로딩/빈 상태 처리, 스캔 중 추출 차단(`loadingIndex`), 저장 파일명 120자 코드포인트 제한(`sanitizeSaveName`), 폴더 다이얼로그 예외 처리를 포함한다.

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

- **`cargo build --release`로 실행 파일을 만들지 말 것.** 화면 파일이 빠져, 켜면 "localhost 연결을 거부했습니다"만 나온다(2026-12-31에 만든 것이 그랬다). `src/main.rs`가 컴파일 단계에서 막는다. 만든 뒤에는 창 제목만 보지 말고 목록이 뜨는지까지 볼 것.
- **빌드 산출물 경로:** `publish\grc-bms-viewer-rs.exe` (`12,399,616 bytes` / `11.83 MB`, 2027-01-01 릴리즈 빌드 복사본)

> **쓰는 실행 파일은 `publish\grc-bms-viewer-rs.exe`에 둔다(Git 제외, 2026-12-26):** `src-tauri\target`은 디스크를 정리할 때 통째로 지워져 EXE까지 두 번 사라졌다. 새로 빌드하면 `target\release`의 EXE를 `publish`로 복사한다.

## 실측 검증 결과 (2026-12-20)
- 대상 경로: `H:\GUNVOLT RECORDS Cychronicle hwa`
- 번들 404개 병렬 스캔 → **73곡** (Addon 0곡), **244개 차트**, 커버 **54곡**, 음원 **43곡** (콜드 캐시 `20,700 ms` / 웜 캐시 `201 ms`)
- 샘플 검증(`GV1_001` / `GV1_001_EASY`): BPM 150, 노트 106(탭 90, 홀드 16, 플릭 0), BMS `1,274 bytes`, 커버 PNG `393,262 bytes`, 오디오 FSB5 `3,446,752 bytes` (`37 ms`)
- 컴파일 경고 0개, `cargo test --lib` 49/49 통과(2027-01-01), `npm run build` 통과 (`cargo clippy --all-targets` 오류 0건; 기존 스타일 경고 8/9건 유지 — 공유 파일 `src-tauri/src/jackets/pixels.rs` 4건 포함).

## 노트를 놓는 격자 (2026-12-23)

- 노트와 BPM 변경은 한 마디 **768분할**에 반올림해 놓고, 줄 길이는 최대공약수로 줄인다(`src-tauri/src/bms_exporter.rs`의 `fine_tick`). 닷넷판 `BmsEventGrid.BasePos`와 같은 규칙이며, 두 판을 함께 고친다.
- 예전에는 192분할에 먼저 반올림하고 칸이 겹칠 때만 768분할을 썼다. 그래서 5·7연음처럼 격자 밖에 놓인 노트가 최대 1/384마디(BPM 120에서 5.2ms) 어긋났다. **192분할로 되돌리지 말 것.**
- 전체 244개 채보를 GRC2 파서로 다시 읽은 비교: 못 찾은 노트 3 → 0개(최대 1.04ms). 달라진 것은 `Preview_*` 연습 채보뿐이라 다시 뽑지 않아도 된다.
- 두 판 비교(2026-12-23): 244개 채보의 이벤트가 두 판에서 모두 같다.
- 테스트: `grid_*` 포함 `cargo test --lib` 39개 통과.

## 곡 목록과 자켓 (2026-12-23)

- 왼쪽 목록은 리듬게임 곡 목록처럼 **맨 왼쪽에 자켓**이 온다. 자켓을 빼거나 글자만 있는 목록으로 되돌리지 말 것(사용자 요청). 닷넷판 `grc-bms-viewer`도 같은 모양이다.
- 자켓 출처: `ArtWork_<곡ID>`(상세 화면의 커버와 같음, `_FULL` 폴백 포함). 시험용·튜토리얼 채보 19개는 그림이 없다.
- 음원 출처(2026-12-24): `PCD_RHYTHM_<곡ID>`. **`_FULL`은 짧은 판과 같은 음원을 쓴다**(음원 파일이 원래 전곡 길이이고 짧은 판이 앞부분만 쓴다. 게임 코드의 `getMusicIDToString(id, isFullIsSameShort)`와 같은 뜻). 예전에는 자켓만 짧은 판에서 찾아 `_FULL` 11곡에 음원이 없었다.
- 음원이 끝난 뒤에 노트가 남은 채보가 9개 있다(GV1_004, GV3_006, GV3_010, GVA1_006, GVN_001의 일부 난이도). 게임 원본이 그런 것이므로 변환 오류로 보고 지우지 말 것.
- 제목 출처: 언어 표 `MusicNameTable`. 키 목록과 언어별 글이 서로 다른 번들에 있어 번들을 훑는 동안 모아 두었다가 맞추고(`titles.rs`), 한국어 → 일본어 → 영어 순으로 쓴다. `_FULL`은 표에 없어 원래 제목 뒤에 `(FULL)`을 붙인다.
- 화면에 보이는 제목·아티스트는 목록과 상세 제목에만 쓴다. BMS의 `#TITLE`과 추출 폴더 이름은 전과 같다.
- `src-tauri/src/jackets/`, `src/SongRow.tsx`, `src/song-row.css`는 `-rs` 뷰어 8곳이 함께 쓰는 같은 파일이다. **한 곳만 고치지 말 것.** 게임마다 다른 것은 자켓 위치(`JacketRef`)와 제목(`ListRow`)을 정하는 부분뿐이다.
- `src-tauri/src/texture_png.rs`(Unity 텍스처 → PNG)도 `-rs` 뷰어 일곱 곳(UNBEATABLE 제외)이 같은 파일을 쓴다. 텍스처 형식을 더하거나 고치면 일곱 곳에 함께 넣는다.
- `src-tauri/src/ffmpeg_runner.rs`(FFmpeg 찾기·변환·시간 제한)는 deflate·grc·muse-dash·stargazer·startrail·unbeatable 여섯 곳이 같은 파일을 쓴다. 시간을 넘겨 FFmpeg를 끈 뒤 stderr 스레드를 `join`하지 않는다. 껍데기 exe가 띄운 자식이 파이프를 쥐고 있으면 `join`이 끝나지 않아 시간 제한이 듣지 않는다(2026-12-31에 실제로 그랬다).
- 읽는 방식: 줄은 가상 목록이 아니라 `<img loading="lazy">`로 그린다. 보이는 줄의 그림을 `http://jacket.localhost/<곡 ID>`로 요청하면 `jackets::serve`가 작업자 2개로 읽는다. 방금 보인 것이 먼저고, 한 파일은 한 작업자만 연다. 번들은 풀지 않고 필요한 조각만 읽는다.
- 줄인 그림(짧은 변 112px PNG)은 `%LOCALAPPDATA%\hwa-bms-viewer-rs\jackets\grc`에 남아 다음 실행 때 바로 나온다. 게임 파일의 크기나 수정 시각이 바뀌면 새로 읽고, 4000장을 넘으면 오래된 것부터 지운다. 폴더를 통째로 지워도 된다.
- 화면 배치: `.workspace`의 오른쪽 칸은 `minmax(0, 1fr)`이다. `1fr`로 두면 긴 BMS 줄이 칸을 창보다 넓게 밀어내 추출·복사·저장 버튼이 잘린다(DEFLATE에서 실제로 잘려 있었다).
- 자켓을 읽지 못하면 ♪ 칸으로 두고 목록·변환·추출은 그대로 돌아간다.
- 확인: 단위 시험 35개. 실제 게임 자료로 모든 곡의 제목·아티스트·자켓을 읽어 닷넷판과 대조했고, 앱을 띄워 목록·선택·체크·중간으로 바로 내리기를 확인했다.
  - 모든 곡 표로 뽑기: `$env:JACKET_ROWS="C:\경로\rows.tsv"; cargo test --release --lib -- --nocapture`

## UI/UX · 비동기 IPC · 일괄 추출 최적화 (2026-12-31)

- **프론트엔드(`src/App.tsx`, `src/styles.css`):** `SongRow`에 `useCallback` 안정 핸들러(`onSelectId`/`onCheckId`) 전달, `searchBlobs` 메모이제이션 및 `.normalize("NFC").toLowerCase()` 적용, 검색어·BMS/원문 `<pre>`에 `useDeferredValue` 적용, 검색창 `Escape`/지우기 버튼(`X`) 추가, 곡 목록 `ArrowUp`/`ArrowDown` 키보드 탐색(`data-song-id` `scrollIntoView`), 상세 로드 `detailReqRef` 세대 가드, `export-progress` 진행률 표시.
- **백엔드(`src-tauri/src/lib.rs`, `media_exporter.rs`):** `get_default_paths`, `save_text_file`, `open_folder`에 `#[tauri::command(async)]` 적용, `export_batch_with_progress`에 `rayon` 워커 상한(최대 4) 및 `export-progress` 쓰로틀링(80ms 간격 + 마지막 완료 즉시 전송) 추가, FFmpeg stderr 64 KiB 상한(지금은 `ffmpeg_runner.rs`) 및 테스트 `Command::new("cmd")`에 `CREATE_NO_WINDOW`(`0x08000000`) 보강.

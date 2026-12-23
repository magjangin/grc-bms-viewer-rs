[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> この文書は韓国語 README の翻訳です。

# grc-bms-viewer-rs

**GUNVOLT RECORDS Cychronicle** 専用のスタンドアロン・バンドル BMS・カバーアート・音源抽出ビューアです。
C#/.NET 10 + Avalonia で作られた `grc-bms-viewer` を **Tauri v2 + Rust + React** に移植したバージョンです。

## 主な機能
- 曲リスト：ゲーム画面のように左端にジャケットを表示し、曲名で表示します。曲名・IDで検索できます。
- `StreamingAssets\aa\StandaloneWindows64\*.bundle` と `DataAddon\**\*.bundle`（サブフォルダを含む）を並列でスキャンします。
- `TextAsset`（`allNoteData` 譜面 / `bpmMap` 楽曲データ）、`Texture2D`（`ArtWork_<ID>`）、`AudioClip`（`PCD_RHYTHM_<ID>`）を探して楽曲ごとにまとめます。接尾辞 `_EASY`、`_NORMAL`、`_HARD`、`_EXPART`、`_EXPERT` で難易度を分けます。
- FairyNoteData JSON 譜面を読み込み、BPM 変化、ロングノーツ、フリック、8 レーン（`L0..L3`、`R0..R3`）を計算します。
- 譜面を `#BMSEDITER_PROFILE gunvolt` 仕様の `.bms` に戻します。
- 楽曲の検索・フィルター（`전체`（すべて） / `기본 곡`（基本楽曲） / `DataAddon` / `음원 있음`（音源あり） / `커버 있음`（カバーアートあり））、難易度別の BMS プレビュー・コピー・保存、元の JSON の表示に対応しています。
- チェックした楽曲を一括で抽出します。音源形式（`ogg` / `mp3` / `wav` / `flac`）と含める項目（`커버 PNG`（カバーアート PNG）、`전 난이도 BMS`（全難易度の BMS）、`info.json`、`음원 태그·커버 임베딩`（音源タグ・カバーアートの埋め込み）、`한 폴더에 평탄 저장`（1 つのフォルダにフラットに保存））を選べます。

## BMS 変換仕様
- `#BMSEDITER_PROFILE gunvolt`
- チャンネル: 左 3 レーン `16`、`11`、`12` / 右 3 レーン `14`、`15`、`18`（`13` は使用しません）
- `#WAV01 tap.wav`、`#WAV02 hold_start.wav`、`#WAV03 flick.wav`、`#WAV19 hold_end.wav`
- BPM 変化はチャンネル `08`（`#BPM01`..`#BPMFF`）
- 1 小節あたり 192 ティックで配置したあと、最大公約数で約分します。

## BMS 出力ルール
- **オフセット:** 最初の `bpmMap` 項目の `startSample`（48 kHz サンプルクロック）を小節 0 の音源時刻とみなします。それより前のノートは最初の BPM で遡って計算します（以前のように小節 0 へ切り詰めません）。 この時刻を `T0` 秒とすると、`#BMSEDITER_PROFILE` の直後に `#BMSEDITER_OFFSET <-T0×1000>`（ms、小数 4 桁まで、0 なら省略）を書きます。エディタではチャート時間 = 音源時間 + ms/1000 なので、すべてのノートでチャート時間 − 音源時間が同じ値になります。小節 0 より前のノートがある場合は整数小節のリードインを付け、オフセットに反映します。
- **重なりの処理:** 同じチャンネル・同じ位置のイベントは上書きしません。重なる、または 192 分割では位置が丸められる小節行だけ 384 → 768 分割に細かくし、768 でも重なる場合（同時ノート、ホールド終端 = 次のホールド始点）はホールド終端マーカーをその場に残し、もう一方を 1/768 小節隣の空き位置へ移します。空きがない場合のみ統合し、件数を警告で表示します。
- **BPM テーブル:** 1e-6 単位で同じ値をまとめ、`#BPM01`..`#BPMFF`（255 個）まで書きます。収まらない変更は件数を警告で表示します。
- **警告・エラー表示:** 変換警告（重なりの統合、BPM テーブル超過、無効な BPM のスキップ）は BMS タブの黄色いボックスと抽出ログに、ファイル書き込み・音源タグ埋め込みの警告は抽出ログに、読み込めなかった譜面は赤いボックスとステータスバーに理由付きで表示されます。
- **ヘッダー・入力の安全処理:** `#TITLE` の改行・制御文字はスペースに置き換え、非有限（`NaN`/`Infinity`）または 0 以下の BPM は `120` にフォールバックします。
- **ファイル名:** 禁止文字（`<>:"/\|?*`）と制御文字は `_` に置き換え、120 文字で切ってから末尾の空白・ピリオドを削除します。`CON`・`PRN`・`AUX`・`NUL`・`CONIN$`・`CONOUT$`・`COM1`–`COM9`・`LPT1`–`LPT9`（大文字小文字・拡張子を問わない）には `_` を付け、1 回の抽出内で重複する名前には番号を付けます。

## 既知の制限
- 音楽データ最上位の `Offset`・`StartSample` フィールドは意味が未確認のため適用しません。ノートの `perfectSample` クロックが音源と一致すると仮定しており、実際のゲーム音源での同期は未検証です。
- サブレーン 2・3 はどちらもチャンネル `12` に集まるため、同時刻の 2 ノートは 1/768 小節（120 BPM で約 2.6 ms）ずれた 2 ノートとして出力されます。
- BPM の種類が 255 を超えると、超過分の変更は出力されず警告のみ表示されます。

## 技術スタック
- Tauri 2（`tauri-plugin-dialog`）
- Rust: `rayon`, `lz4_flex`, `lzma-rs`, `texture2ddecoder`, `png`, `lofty`
- React 19 + TypeScript + Vite

UnityFS バンドル（LZ4/LZMA/非圧縮）、SerializedFile、TypeTree は外部ツールを使わず、Rust のコードで直接読み込みます。

## 必要環境
- Windows
- Node.js と npm
- Rust ツールチェーン（`cargo`）と Tauri v2 のビルド環境
- FFmpeg: 音源の変換に使います。`C:\ffmpeg\bin\ffmpeg.exe` または `PATH` 上にある `ffmpeg.exe` を探します。
- ゲームのインストールフォルダ: アプリが既定のパスを先に探します。見つからない場合は、アプリ上で直接選択してください。

## ビルドと実行
```powershell
npm install
npx tauri dev                 # 開発モードで実行
npx tauri build --no-bundle   # Release の単一実行ファイルを作成
```
実行ファイルは `src-tauri\target\release\grc-bms-viewer-rs.exe` に作成されます。

## テスト
```powershell
npm run build                 # フロントエンドの型チェック (tsc) + 本番ビルド
cd src-tauri
cargo test --release -- --nocapture
cargo clippy --all-targets    # Rust 静的チェック（任意）
```
ゲームフォルダが見つからない場合、実際のゲームフォルダを使うテストはスキップされます。

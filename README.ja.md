[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> この文書は韓国語 README の翻訳です。

# grc-bms-viewer-rs

**GUNVOLT RECORDS Cychronicle** 専用のスタンドアロン・バンドル BMS・カバーアート・音源抽出ビューアです。
C#/.NET 10 + Avalonia で作られた `grc-bms-viewer` を **Tauri v2 + Rust + React** に移植したバージョンです。

## 主な機能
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
cd src-tauri
cargo test --release -- --nocapture
```
ゲームフォルダが見つからない場合、実際のゲームフォルダを使うテストはスキップされます。

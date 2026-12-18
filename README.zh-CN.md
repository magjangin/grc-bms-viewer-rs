[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> 本文是韩文 README 的翻译。

# grc-bms-viewer-rs

**GUNVOLT RECORDS Cychronicle** 专用的独立资源包 BMS · 封面图 · 音频提取查看器。
本项目是将基于 C#/.NET 10 + Avalonia 开发的 `grc-bms-viewer` 移植到 **Tauri v2 + Rust + React** 的版本。

## 主要功能
- 并行扫描 `StreamingAssets\aa\StandaloneWindows64\*.bundle` 和 `DataAddon\**\*.bundle`（含子文件夹）。
- 查找 `TextAsset`（`allNoteData` 谱面 / `bpmMap` 音乐数据）、`Texture2D`（`ArtWork_<ID>`）和 `AudioClip`（`PCD_RHYTHM_<ID>`），并按曲目分组。根据后缀 `_EASY`、`_NORMAL`、`_HARD`、`_EXPART`、`_EXPERT` 区分难度。
- 读取 FairyNoteData JSON 谱面，计算 BPM 变化、长条、滑动以及 8 轨道（`L0..L3`、`R0..R3`）。
- 将谱面还原为 `#BMSEDITER_PROFILE gunvolt` 规格的 `.bms`。
- 支持曲目搜索与筛选（`전체`（全部）/ `기본 곡`（基础曲目）/ `DataAddon` / `음원 있음`（有音频）/ `커버 있음`（有封面图））、按难度预览·复制·保存 BMS，以及查看原始 JSON。
- 可一次性导出勾选的曲目。可选择音频格式（`ogg` / `mp3` / `wav` / `flac`）和包含项（`커버 PNG`（封面图 PNG）、`전 난이도 BMS`（全难度 BMS）、`info.json`、`음원 태그·커버 임베딩`（音频标签·嵌入封面）、`한 폴더에 평탄 저장`（平铺保存到同一文件夹））。

## BMS 转换规格
- `#BMSEDITER_PROFILE gunvolt`
- 通道：左侧 3 轨道 `16`、`11`、`12` / 右侧 3 轨道 `14`、`15`、`18`（不使用 `13`）
- `#WAV01 tap.wav`、`#WAV02 hold_start.wav`、`#WAV03 flick.wav`、`#WAV19 hold_end.wav`
- BPM 变化使用通道 `08`（`#BPM01`..`#BPMFF`）
- 按每小节 192 tick 排布后，再用最大公约数化简。

## 技术栈
- Tauri 2（`tauri-plugin-dialog`）
- Rust：`rayon`、`lz4_flex`、`lzma-rs`、`texture2ddecoder`、`png`、`lofty`
- React 19 + TypeScript + Vite

UnityFS 资源包（LZ4/LZMA/未压缩）、SerializedFile 和 TypeTree 均由 Rust 代码直接读取，无需外部工具。

## 环境要求
- Windows
- Node.js 和 npm
- Rust 工具链（`cargo`）和 Tauri v2 构建环境
- FFmpeg：用于音频转换。会查找 `C:\ffmpeg\bin\ffmpeg.exe` 或 `PATH` 中的 `ffmpeg.exe`。
- 游戏安装目录：应用会先查找默认路径，找不到时在应用中手动选择即可。

## 构建与运行
```powershell
npm install
npx tauri dev                 # 以开发模式运行
npx tauri build --no-bundle   # 生成 Release 单文件可执行程序
```
可执行文件会生成在 `src-tauri\target\release\grc-bms-viewer-rs.exe`。

## 测试
```powershell
cd src-tauri
cargo test --release -- --nocapture
```
如果找不到游戏文件夹，将跳过针对实际游戏文件夹的测试。

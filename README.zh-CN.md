[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> 本文是韩文 README 的翻译。

# grc-bms-viewer-rs

**GUNVOLT RECORDS Cychronicle** 专用的独立资源包 BMS · 封面图 · 音频提取查看器。
本项目是将基于 C#/.NET 10 + Avalonia 开发的 `grc-bms-viewer` 移植到 **Tauri v2 + Rust + React** 的版本。

## 主要功能
- 曲目列表：像游戏里一样在最左侧显示封面，并显示曲名；可按曲名或 ID 搜索。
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

## BMS 输出规则
- **偏移：** 将第一个 `bpmMap` 条目的 `startSample`（48 kHz 采样时钟）视为第 0 小节的音频时刻。早于它的音符按第一个 BPM 向前推算（不再截到第 0 小节）。 设该时刻为 `T0` 秒，则在 `#BMSEDITER_PROFILE` 下一行写入 `#BMSEDITER_OFFSET <-T0×1000>`（毫秒，最多 4 位小数，为 0 时省略）。编辑器按 谱面时间 = 音频时间 + ms/1000 处理，因此每个音符的 谱面时间 − 音频时间 都相同。若有音符早于第 0 小节，会补整数小节的前导并计入偏移。
- **重叠处理：** 同一通道同一位置的事件不会被覆盖。仅对发生重叠、或 192 细分会使位置被取整的小节行，把细分提高到 384、768；若在 768 仍重叠（同时音符、长按结尾 = 下一长按开头），长按结尾标记保持原位，把另一事件移到相邻 1/768 小节的空位。只有找不到空位时才合并，并以警告显示数量。
- **BPM 表：** 按 1e-6 精度合并相同值，最多写入 `#BPM01`..`#BPMFF`（255 个）。放不下的变速会以警告显示数量。
- **警告与错误：** 转换警告（重叠合并、BPM 表超出、跳过无效 BPM）显示在 BMS 标签页的黄色框和导出日志中；文件写入和音频标签嵌入警告显示在导出日志中；读取失败的谱面会连同原因显示在红色框和状态栏中。
- **头部与输入安全处理：** `#TITLE` 中的换行符和控制字符会被替换为空格，非有限（`NaN`/`Infinity`）或不大于 0 的 BPM 会回退为 `120`。
- **文件名：** 禁用字符（`<>:"/\|?*`）和控制字符替换为 `_`，截断到 120 个字符后去掉末尾空格和句点。`CON`、`PRN`、`AUX`、`NUL`、`CONIN$`、`CONOUT$`、`COM1`–`COM9`、`LPT1`–`LPT9`（不区分大小写，带不带扩展名均算）会加 `_`，同一次导出内重名的文件会加编号。

## 已知限制
- 音乐数据顶层的 `Offset`、`StartSample` 字段含义尚未确认，因此不予应用。假定音符的 `perfectSample` 时钟与音频一致，尚未用实际游戏音频验证同步。
- 子轨道 2、3 都映射到通道 `12`，因此同一时刻的两个音符会输出为相差 1/768 小节（120 BPM 时约 2.6 ms）的两个音符。
- BPM 种类超过 255 个时，超出的变速不会输出，只显示警告。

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
npm run build                 # 前端类型检查 (tsc) + 生产构建
cd src-tauri
cargo test --release -- --nocapture
cargo clippy --all-targets    # Rust 静态检查（可选）
```
如果找不到游戏文件夹，将跳过针对实际游戏文件夹的测试。

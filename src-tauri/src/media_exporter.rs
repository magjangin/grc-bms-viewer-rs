use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::Tag;
use rayon::prelude::*;

use crate::bms_exporter;
use crate::bundle_scanner;
use crate::models::{ExtractBatchResult, ExtractOptions, SongEntry, SongExportResult};
use crate::unity_bundle::{
    AssetValue, SerializedFile, UnityBundle, CLASS_AUDIO_CLIP, CLASS_TEXTURE2D,
};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_STDERR_BYTES: usize = 64 * 1024;
const MAX_EXPORT_WORKERS: usize = 4;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(80);

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    pub completed: usize,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// 대상과 같은 디렉터리에 임시 파일을 쓴 뒤 원자적으로 교체하고, 실패 시 임시 파일을 정리한다.
pub(crate) fn write_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .ok_or_else(|| format!("유효하지 않은 파일 경로입니다: {}", path.display()))?;
    let mut tmp_name = OsString::from(".");
    tmp_name.push(file_name);
    tmp_name.push(format!(".tmp_{}_{}", std::process::id(), seq));
    let tmp_path = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    };
    fs::write(&tmp_path, bytes).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("임시 파일 저장 실패: {e}")
    })?;
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("파일 교체 실패: {e}")
    })?;
    Ok(())
}

fn wait_child_with_timeout(
    child: &mut Child,
    timeout: Duration,
) -> Result<(std::process::ExitStatus, String), String> {
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe
                .by_ref()
                .take(MAX_STDERR_BYTES as u64)
                .read_to_end(&mut buf);
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(h) = stderr_handle {
                        let _ = h.join();
                    }
                    return Err(format!(
                        "FFmpeg 변환 시간 초과 ({}초)",
                        timeout.as_secs().max(1)
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(h) = stderr_handle {
                    let _ = h.join();
                }
                return Err(format!("FFmpeg 상태 확인 실패: {e}"));
            }
        }
    };

    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    Ok((status, stderr))
}

fn unique_temp_path(ext: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "grc_bms_rs_{}_{}_{}.{}",
        std::process::id(),
        ts,
        seq,
        ext
    ))
}

/// FFmpeg 탐색
pub fn find_ffmpeg() -> Option<PathBuf> {
    let c_default = PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe");
    if c_default.is_file() {
        return Some(c_default);
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let cand = dir.join("ffmpeg.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(local);
        for sub in [
            r"MuseDashBmsViewer\ffmpeg\ffmpeg.exe",
            r"MuseDashBgmTool\ffmpeg\ffmpeg.exe",
            r"YouTubeTool\ffmpeg\ffmpeg.exe",
        ] {
            let cand = base.join(sub);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

const MAX_TEXTURE_DIM: i64 = 16384;

/// Texture2D(Unity) → 상하 반전 RGBA → PNG 바이트
pub fn extract_cover_png(bundle_path: &Path, preferred_asset: Option<&str>) -> Option<Vec<u8>> {
    let bundle = UnityBundle::open(bundle_path).ok()?;
    let entry = bundle.main_assets_entry()?;
    let bytes = bundle.entry_bytes(entry)?;
    let sf = SerializedFile::parse(bytes).ok()?;

    let pref = preferred_asset.unwrap_or("").trim();
    let mut chosen: Option<AssetValue> = None;

    if !pref.is_empty() {
        for obj in sf.objects_of_class(CLASS_TEXTURE2D) {
            let Some(name) = sf.read_object_name(obj) else {
                continue;
            };
            if !name.eq_ignore_ascii_case(pref) {
                continue;
            }
            let Ok(val) = sf.read_object(obj) else {
                continue;
            };
            let w = val.get("m_Width").and_then(AssetValue::as_i64).unwrap_or(0);
            let h = val.get("m_Height").and_then(AssetValue::as_i64).unwrap_or(0);
            if w > 0 && h > 0 && w <= MAX_TEXTURE_DIM && h <= MAX_TEXTURE_DIM {
                chosen = Some(val);
                break;
            }
        }
    }

    if chosen.is_none() {
        for obj in sf.objects_of_class(CLASS_TEXTURE2D) {
            let Ok(val) = sf.read_object(obj) else {
                continue;
            };
            let name = val
                .get("m_Name")
                .and_then(AssetValue::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let w = val.get("m_Width").and_then(AssetValue::as_i64).unwrap_or(0);
            let h = val.get("m_Height").and_then(AssetValue::as_i64).unwrap_or(0);
            if w <= 0 || h <= 0 || w > MAX_TEXTURE_DIM || h > MAX_TEXTURE_DIM {
                continue;
            }
            if chosen.is_none() || name.contains("artwork") || name.contains("cover") {
                chosen = Some(val);
            }
        }
    }

    let tex = chosen?;
    let w_i64 = tex.get("m_Width").and_then(AssetValue::as_i64)?;
    let h_i64 = tex.get("m_Height").and_then(AssetValue::as_i64)?;
    if w_i64 <= 0 || h_i64 <= 0 || w_i64 > MAX_TEXTURE_DIM || h_i64 > MAX_TEXTURE_DIM {
        return None;
    }
    let width = usize::try_from(w_i64).ok()?;
    let height = usize::try_from(h_i64).ok()?;
    let width_u32 = u32::try_from(w_i64).ok()?;
    let height_u32 = u32::try_from(h_i64).ok()?;
    let fmt = i32::try_from(tex.get("m_TextureFormat").and_then(AssetValue::as_i64)?).ok()?;

    let mut img_bytes = tex
        .get("image data")
        .and_then(AssetValue::as_bytes)
        .map(|b| b.to_vec())
        .unwrap_or_default();

    if img_bytes.is_empty() {
        if let Some(sd) = tex.get("m_StreamData") {
            let offset = sd.get("offset").and_then(AssetValue::as_u64).unwrap_or(0);
            let size = sd.get("size").and_then(AssetValue::as_u64).unwrap_or(0);
            let path = sd.get("path").and_then(AssetValue::as_str).unwrap_or("");
            if size > 0 {
                if let Some(res) = bundle.find_resource_bytes(path, offset, size) {
                    img_bytes = res.to_vec();
                }
            }
        }
    }
    if img_bytes.is_empty() {
        return None;
    }

    let rgba = decode_unity_texture(&img_bytes, width, height, fmt)?;
    encode_flipped_png(&rgba, width_u32, height_u32)
}

pub fn cover_to_data_url(png_bytes: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    format!("data:image/png;base64,{b64}")
}

fn alloc_u32_buf(count: usize) -> Option<Vec<u32>> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(count).ok()?;
    buf.resize(count, 0u32);
    Some(buf)
}

fn u32_bgra_to_rgba(pixels: &[u32]) -> Option<Vec<u8>> {
    let byte_len = pixels.len().checked_mul(4)?;
    let mut out = Vec::new();
    out.try_reserve_exact(byte_len).ok()?;
    for &p in pixels {
        let b = (p & 0xFF) as u8;
        let g = ((p >> 8) & 0xFF) as u8;
        let r = ((p >> 16) & 0xFF) as u8;
        let a = ((p >> 24) & 0xFF) as u8;
        out.extend_from_slice(&[r, g, b, a]);
    }
    Some(out)
}

fn decode_unity_texture(data: &[u8], w: usize, h: usize, fmt: i32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || w > MAX_TEXTURE_DIM as usize || h > MAX_TEXTURE_DIM as usize {
        return None;
    }
    let count = w.checked_mul(h)?;
    match fmt {
        // RGB24
        3 => {
            let src_len = count.checked_mul(3)?;
            let dst_len = count.checked_mul(4)?;
            if data.len() < src_len {
                return None;
            }
            let mut out = Vec::new();
            out.try_reserve_exact(dst_len).ok()?;
            for chunk in data[..src_len].chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            Some(out)
        }
        // RGBA32
        4 => {
            let byte_len = count.checked_mul(4)?;
            if data.len() < byte_len {
                return None;
            }
            Some(data[..byte_len].to_vec())
        }
        // ARGB32
        5 => {
            let byte_len = count.checked_mul(4)?;
            if data.len() < byte_len {
                return None;
            }
            let mut out = Vec::new();
            out.try_reserve_exact(byte_len).ok()?;
            for c in data[..byte_len].chunks_exact(4) {
                out.extend_from_slice(&[c[1], c[2], c[3], c[0]]);
            }
            Some(out)
        }
        // BGRA32
        14 => {
            let byte_len = count.checked_mul(4)?;
            if data.len() < byte_len {
                return None;
            }
            let mut out = Vec::new();
            out.try_reserve_exact(byte_len).ok()?;
            for c in data[..byte_len].chunks_exact(4) {
                out.extend_from_slice(&[c[2], c[1], c[0], c[3]]);
            }
            Some(out)
        }
        // DXT1 (BC1)
        10 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_bc1(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        // DXT5 (BC3)
        12 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_bc3(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        // BC7
        25 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_bc7(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        // ETC_RGB4
        34 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_etc1(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        // ETC2_RGB
        45 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_etc2_rgb(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        // ETC2_RGBA8
        47 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_etc2_rgba8(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        _ => None,
    }
}

fn encode_flipped_png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let row_bytes = (width as usize).checked_mul(4)?;
    let total_bytes = row_bytes.checked_mul(height as usize)?;
    if rgba.len() < total_bytes {
        return None;
    }
    let mut flipped = Vec::new();
    flipped.try_reserve_exact(total_bytes).ok()?;
    for y in (0..height as usize).rev() {
        let start = y * row_bytes;
        flipped.extend_from_slice(&rgba[start..start + row_bytes]);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(Cursor::new(&mut out), width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(&flipped).ok()?;
    }
    Some(out)
}

/// 번들에서 AudioClip FSB5 원시 데이터 추출 (`m_Resource` 우선 + 인라인 `m_AudioData` 폴백)
pub fn extract_audio_fsb(bundle_path: &Path, preferred_asset: Option<&str>) -> Option<Vec<u8>> {
    let bundle = UnityBundle::open(bundle_path).ok()?;
    let entry = bundle.main_assets_entry()?;
    let bytes = bundle.entry_bytes(entry)?;
    let sf = SerializedFile::parse(bytes).ok()?;

    let pref = preferred_asset.unwrap_or("").trim();
    let mut chosen: Option<AssetValue> = None;

    if !pref.is_empty() {
        for obj in sf.objects_of_class(CLASS_AUDIO_CLIP) {
            let Some(name) = sf.read_object_name(obj) else {
                continue;
            };
            if name.eq_ignore_ascii_case(pref) {
                if let Ok(val) = sf.read_object(obj) {
                    chosen = Some(val);
                    break;
                }
            }
        }
    }

    if chosen.is_none() {
        for obj in sf.objects_of_class(CLASS_AUDIO_CLIP) {
            if let Ok(val) = sf.read_object(obj) {
                chosen = Some(val);
                break;
            }
        }
    }

    let clip = chosen?;
    if let Some(res) = clip.get("m_Resource") {
        let source = res.get("m_Source").and_then(AssetValue::as_str).unwrap_or("");
        let offset = res.get("m_Offset").and_then(AssetValue::as_u64).unwrap_or(0);
        let size = res.get("m_Size").and_then(AssetValue::as_u64).unwrap_or(0);
        if size > 0 {
            if let Some(slice) = bundle.find_resource_bytes(source, offset, size) {
                return Some(slice.to_vec());
            }
        }
    }

    if let Some(audio_data) = clip.get("m_AudioData") {
        if let Some(b) = audio_data.as_bytes() {
            if !b.is_empty() {
                return Some(b.to_vec());
            }
        }
        if let Some(b) = audio_data.get("Array").and_then(AssetValue::as_bytes) {
            if !b.is_empty() {
                return Some(b.to_vec());
            }
        }
    }

    None
}

fn convert_fsb_with_ffmpeg(
    ffmpeg: &Path,
    fsb_path: &Path,
    output_path: &Path,
    format: &str,
) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(fsb_path)
        .arg("-vn");

    match format {
        "mp3" => {
            cmd.args(["-c:a", "libmp3lame", "-b:a", "320k"]);
        }
        "wav" => {
            cmd.args(["-c:a", "pcm_s16le"]);
        }
        "flac" => {
            cmd.args(["-c:a", "flac"]);
        }
        _ => {
            cmd.args(["-c:a", "libvorbis", "-q:a", "8"]);
        }
    }
    cmd.arg(output_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("FFmpeg 실행 실패: {e}"))?;
    let (status, stderr) = wait_child_with_timeout(&mut child, FFMPEG_TIMEOUT)?;
    if !status.success() {
        return Err(format!("FFmpeg 변환 실패 ({format}): {}", stderr.trim()));
    }
    Ok(())
}

fn embed_audio_tags(path: &Path, song: &SongEntry, cover_png: Option<&[u8]>) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "wav" {
        return Ok(());
    }

    let mut tagged = Probe::open(path)
        .map_err(|e| format!("태그 열기 실패: {e}"))?
        .read()
        .map_err(|e| format!("태그 읽기 실패: {e}"))?;

    let tag_type = tagged.primary_tag_type();
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }
    if let Some(tag) = tagged.primary_tag_mut() {
        tag.set_title(song.title.clone());
        tag.set_album("GUNVOLT RECORDS Cychronicle".to_string());
        if let Some(png_bytes) = cover_png {
            let pic = Picture::new_unchecked(
                PictureType::CoverFront,
                Some(MimeType::Png),
                None,
                png_bytes.to_vec(),
            );
            tag.push_picture(pic);
        }
    }

    tagged
        .save_to_path(path, WriteOptions::default())
        .map_err(|e| format!("태그 저장 실패: {e}"))?;
    Ok(())
}

/// 파일·폴더 이름을 Windows/macOS/Linux 모두에서 안전하게 만든다.
/// - 금지 문자(`<>:"/\|?*`)와 제어 문자 → `_`
/// - 120자 제한 후 끝의 공백·마침표 제거, 비면 기본 이름
/// - 예약 장치 이름(CON, PRN, AUX, NUL, COM1-9, LPT1-9; 대소문자·확장자 무관)은 이름 뒤에 `_`
pub fn sanitize_file_name(name: &str) -> String {
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut s: String = name
        .chars()
        .map(|c| {
            if invalid.contains(&c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 120 {
        s = s.chars().take(120).collect();
    }
    s = s
        .trim()
        .trim_end_matches(['.', ' '])
        .to_string();
    if s.is_empty() {
        s = "untitled".to_string();
    }
    if is_reserved_device_name(&s) {
        let stem_end = s.find('.').unwrap_or(s.len());
        s.insert(stem_end, '_');
    }
    s
}

/// Windows 예약 장치 이름인지 (`con`, `Com7.bms`, `LPT9.txt` 등)
fn is_reserved_device_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    match (stem.get(..3), stem.get(3..)) {
        (Some("COM" | "LPT"), Some(n)) => {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        }
        _ => false,
    }
}

fn temp_audio_path(out_base: &Path, ext: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut os = OsString::from(out_base.as_os_str());
    os.push(format!(".tmp_{}_{}.{ext}", std::process::id(), seq));
    PathBuf::from(os)
}

fn write_audio_formats(
    fsb_bytes: &[u8],
    ffmpeg: &Path,
    out_base: &Path,
    formats: &[String],
    tag_song: Option<&SongEntry>,
    cover_png: Option<&[u8]>,
    warnings: &mut Vec<String>,
) -> Result<Vec<String>, String> {
    let temp_fsb = unique_temp_path("fsb");
    fs::write(&temp_fsb, fsb_bytes).map_err(|e| format!("임시 FSB 저장 실패: {e}"))?;
    let _fsb_guard = TempFileGuard(temp_fsb.clone());

    let mut written = Vec::new();
    let mut seen_formats = HashSet::new();
    for fmt in formats {
        let f = fmt.trim().to_ascii_lowercase();
        if !matches!(f.as_str(), "ogg" | "mp3" | "wav" | "flac") {
            continue;
        }
        if !seen_formats.insert(f.clone()) {
            continue;
        }
        let mut out_os = OsString::from(out_base.as_os_str());
        out_os.push(".");
        out_os.push(&f);
        let out_path = PathBuf::from(out_os);
        let temp_out = temp_audio_path(out_base, &f);
        if let Err(e) = convert_fsb_with_ffmpeg(ffmpeg, &temp_fsb, &temp_out, &f) {
            let _ = fs::remove_file(&temp_out);
            warnings.push(e);
            continue;
        }
        if let Some(song) = tag_song {
            if let Err(e) = embed_audio_tags(&temp_out, song, cover_png) {
                warnings.push(format!("음원 태그 임베딩 실패 ({f}): {e}"));
            }
        }
        if let Err(e) = fs::rename(&temp_out, &out_path) {
            let _ = fs::remove_file(&temp_out);
            warnings.push(format!("음원 파일 저장 실패 ({f}): {e}"));
            continue;
        }
        written.push(out_path.to_string_lossy().to_string());
    }

    Ok(written)
}

fn export_single_song(
    song: &SongEntry,
    out_root: &Path,
    options: &ExtractOptions,
    ffmpeg: Option<&Path>,
    flat_base: Option<String>,
) -> SongExportResult {
    let mut exported_files = Vec::new();
    let mut warnings = Vec::new();
    let mut bms_count = 0usize;

    let (dir, prefix, music_base, cover_name, info_name) = if options.flat_layout {
        let base = flat_base.unwrap_or_else(|| sanitize_file_name(&song.id));
        (
            out_root.to_path_buf(),
            format!("{base}_"),
            base.clone(),
            format!("{base}_cover.png"),
            format!("{base}_info.json"),
        )
    } else {
        let folder_name = flat_base.unwrap_or_else(|| sanitize_file_name(&song.id));
        (
            out_root.join(folder_name),
            String::new(),
            "music".to_string(),
            "cover.png".to_string(),
            "info.json".to_string(),
        )
    };

    let created_dir = !dir.exists();
    if let Err(e) = fs::create_dir_all(&dir) {
        return SongExportResult {
            id: song.id.clone(),
            title: song.title.clone(),
            output_dir: dir.to_string_lossy().to_string(),
            exported_files,
            bms_count: 0,
            warnings,
            error: Some(format!("출력 폴더 생성 실패: {e}")),
        };
    }

    // 1. 커버 PNG (커버 파일 저장 또는 WAV 이외 포맷의 태그 임베딩이 필요할 때만 디코딩)
    let need_embed_cover = options.embed_tags
        && options.formats.iter().any(|f| {
            matches!(
                f.trim().to_ascii_lowercase().as_str(),
                "ogg" | "mp3" | "flac"
            )
        });
    let mut cover_png: Option<Vec<u8>> = None;
    if options.include_cover || need_embed_cover {
        if let Some(cb) = song.cover_bundle_path.as_deref() {
            cover_png = extract_cover_png(Path::new(cb), song.cover_asset_name.as_deref());
        }
        if options.include_cover {
            if let Some(ref png_bytes) = cover_png {
                let p = dir.join(&cover_name);
                match write_file_atomic(&p, png_bytes) {
                    Ok(()) => exported_files.push(p.to_string_lossy().to_string()),
                    Err(e) => warnings.push(format!("커버 PNG 저장 실패: {e}")),
                }
            } else {
                warnings.push("커버 이미지를 찾지 못했습니다.".into());
            }
        }
    }

    // 2. 음원 (AudioClip FSB5 → FFmpeg)
    if !options.formats.is_empty() {
        if let Some(ab) = song.audio_bundle_path.as_deref() {
            if let Some(fsb) = extract_audio_fsb(Path::new(ab), song.audio_asset_name.as_deref()) {
                if let Some(ff) = ffmpeg {
                    match write_audio_formats(
                        &fsb,
                        ff,
                        &dir.join(&music_base),
                        &options.formats,
                        if options.embed_tags { Some(song) } else { None },
                        cover_png.as_deref(),
                        &mut warnings,
                    ) {
                        Ok(files) => exported_files.extend(files),
                        Err(e) => warnings.push(e),
                    }
                } else {
                    warnings.push("FFmpeg를 찾지 못해 음원 변환을 건너뛰었습니다.".into());
                }
            } else {
                warnings.push("AudioClip FSB5 데이터를 추출하지 못했습니다.".into());
            }
        } else {
            warnings.push("매칭되는 AudioClip 번들이 없습니다.".into());
        }
    }

    // 3. 전 난이도 BMS
    let mut chart_meta = Vec::new();
    if options.include_bms || options.include_info {
        let mut used = HashSet::new();
        for slot in &song.charts {
            match bundle_scanner::load_chart(song, slot) {
                Ok(chart) => {
                    let bms_out = bms_exporter::to_bms(&chart, Some(&song.title));
                    warnings.extend(
                        bms_out
                            .warnings
                            .iter()
                            .map(|w| format!("차트 '{}': {w}", slot.name)),
                    );
                    if options.include_bms {
                        let base = sanitize_file_name(&slot.name);
                        let mut candidate = format!("{prefix}{base}.bms");
                        let mut dup = 2;
                        while !used.insert(candidate.to_ascii_lowercase()) {
                            candidate = format!("{prefix}{base}_{dup}.bms");
                            dup += 1;
                        }
                        let p = dir.join(&candidate);
                        match write_file_atomic(&p, bms_out.text.as_bytes()) {
                            Ok(()) => {
                                exported_files.push(p.to_string_lossy().to_string());
                                bms_count += 1;
                            }
                            Err(e) => warnings.push(format!("BMS 저장 실패 ('{candidate}'): {e}")),
                        }
                    }
                    chart_meta.push(serde_json::json!({
                        "name": slot.name,
                        "difficultyLabel": slot.difficulty_label,
                        "initialBpm": chart.initial_bpm,
                        "durationSec": chart.duration_sec,
                        "noteCount": chart.notes.len(),
                        "tapCount": chart.tap_count(),
                        "holdCount": chart.hold_count(),
                        "flickCount": chart.flick_count(),
                        "maxMeasure": bms_out.max_measure,
                    }));
                }
                Err(e) => warnings.push(format!("차트 '{}' 로드 실패: {e}", slot.name)),
            }
        }
    }

    let info_only = !options.include_bms && !options.include_cover && options.formats.is_empty();

    // 4. info.json (다른 산출물이 있거나 info.json 단독 추출일 때만 생성)
    if options.include_info && (!exported_files.is_empty() || info_only) {
        let info_obj = serde_json::json!({
            "id": song.id,
            "title": song.title,
            "isAddon": song.is_addon,
            "hasCover": song.has_cover,
            "hasAudio": song.has_audio,
            "hasMusicData": song.has_music_data,
            "charts": chart_meta,
        });
        match serde_json::to_string_pretty(&info_obj) {
            Ok(json) => {
                let p = dir.join(&info_name);
                match write_file_atomic(&p, json.as_bytes()) {
                    Ok(()) => exported_files.push(p.to_string_lossy().to_string()),
                    Err(e) => warnings.push(format!("info.json 저장 실패: {e}")),
                }
            }
            Err(e) => warnings.push(format!("info.json 직렬화 실패: {e}")),
        }
    }

    if exported_files.is_empty() {
        if created_dir && !options.flat_layout {
            let _ = fs::remove_dir(&dir);
        }
        return SongExportResult {
            id: song.id.clone(),
            title: song.title.clone(),
            output_dir: dir.to_string_lossy().to_string(),
            exported_files,
            bms_count: 0,
            warnings: warnings.clone(),
            error: Some(if warnings.is_empty() {
                "추출할 파일이 없습니다.".into()
            } else {
                warnings.join("; ")
            }),
        };
    }

    SongExportResult {
        id: song.id.clone(),
        title: song.title.clone(),
        output_dir: dir.to_string_lossy().to_string(),
        exported_files,
        bms_count,
        warnings,
        error: None,
    }
}

pub fn export_batch_with_progress<F>(
    songs: &[SongEntry],
    out_root: &Path,
    options: &ExtractOptions,
    on_progress: F,
) -> ExtractBatchResult
where
    F: Fn(ExportProgress) + Sync,
{
    let started = Instant::now();
    let ffmpeg = find_ffmpeg();

    // 평탄/폴더 레이아웃 모두 곡 이름을 한 번의 추출 안에서 대소문자 무시로 중복 제거한다.
    let mut flat_names: Vec<Option<String>> = vec![None; songs.len()];
    let mut used = HashSet::new();
    for (i, s) in songs.iter().enumerate() {
        let base = sanitize_file_name(&s.id);
        let mut cand = base.clone();
        let mut n = 2;
        while !used.insert(cand.to_ascii_lowercase()) {
            cand = format!("{base} ({n})");
            n += 1;
        }
        flat_names[i] = Some(cand);
    }

    let total = songs.len();
    let progress_state = Mutex::new((0usize, 0usize, 0usize, Option::<Instant>::None));
    let record_progress = |is_ok: bool| {
        let snapshot = {
            let mut st = progress_state.lock().unwrap_or_else(|e| e.into_inner());
            st.0 += 1;
            if is_ok {
                st.1 += 1;
            } else {
                st.2 += 1;
            }
            let now = Instant::now();
            let due = st.0 >= total
                || match st.3 {
                    None => true,
                    Some(prev) => now.duration_since(prev) >= PROGRESS_INTERVAL,
                };
            if due {
                st.3 = Some(now);
                Some(ExportProgress {
                    completed: st.0,
                    total,
                    succeeded: st.1,
                    failed: st.2,
                })
            } else {
                None
            }
        };
        if let Some(p) = snapshot {
            on_progress(p);
        }
    };

    let run_all = || -> Vec<SongExportResult> {
        songs
            .par_iter()
            .enumerate()
            .map(|(i, s)| {
                let res =
                    export_single_song(s, out_root, options, ffmpeg.as_deref(), flat_names[i].clone());
                record_progress(res.error.is_none());
                res
            })
            .collect()
    };

    let worker_count = total.clamp(1, MAX_EXPORT_WORKERS);
    let results: Vec<SongExportResult> = match rayon::ThreadPoolBuilder::new()
        .num_threads(worker_count)
        .build()
    {
        Ok(pool) => pool.install(run_all),
        Err(_) => run_all(),
    };

    let succeeded = results.iter().filter(|r| r.error.is_none()).count();
    let failed = results.len() - succeeded;

    ExtractBatchResult {
        total: results.len(),
        succeeded,
        failed,
        duration_ms: started.elapsed().as_millis(),
        results,
    }
}

#[cfg(test)]
#[allow(dead_code)]
pub fn export_batch(
    songs: &[SongEntry],
    out_root: &Path,
    options: &ExtractOptions,
) -> ExtractBatchResult {
    export_batch_with_progress(songs, out_root, options, |_| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_handles_reserved_device_names_case_insensitively() {
        for n in [
            "CON", "prn", "Aux", "nul", "CONIN$", "conout$", "COM1", "com5", "Com9", "LPT1",
            "lpt3", "LPT9",
        ] {
            let s = sanitize_file_name(n);
            assert_ne!(s.to_ascii_uppercase(), n.to_ascii_uppercase(), "{n}");
            assert!(!is_reserved_device_name(&s), "{n} -> {s}");
        }
        assert_eq!(sanitize_file_name("com7.bms"), "com7_.bms");
        assert_eq!(sanitize_file_name("COM10"), "COM10");
        assert_eq!(sanitize_file_name("CONSOLE"), "CONSOLE");
        assert_eq!(sanitize_file_name("a:b?c*"), "a_b_c_");
        assert_eq!(sanitize_file_name("  trailing. . "), "trailing");
        assert_eq!(sanitize_file_name("..."), "untitled");
        assert_eq!(sanitize_file_name(&"가".repeat(200)).chars().count(), 120);
    }

    #[test]
    fn decode_unity_texture_rejects_oversized_or_truncated_buffers() {
        assert!(decode_unity_texture(&[0u8; 64], MAX_TEXTURE_DIM as usize + 1, 1, 4).is_none());
        assert!(decode_unity_texture(&[0u8; 64], 0, 16, 4).is_none());
        assert!(decode_unity_texture(&[0u8; 8], 4, 4, 3).is_none());
        assert!(encode_flipped_png(&[0u8; 4], 2, 2).is_none());
    }

    #[test]
    fn write_file_atomic_replaces_target_without_leaving_temp_files() {
        let dir = std::env::temp_dir().join(format!(
            "grc_bms_atomic_test_{}_{}",
            std::process::id(),
            TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("sample.bms");
        write_file_atomic(&target, b"first").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first");
        write_file_atomic(&target, b"second").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second");
        let left: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn temp_file_guard_removes_file_on_drop() {
        let p = unique_temp_path("guard_test");
        fs::write(&p, b"tmp").unwrap();
        assert!(p.exists());
        {
            let _g = TempFileGuard(p.clone());
        }
        assert!(!p.exists());
    }

    #[cfg(windows)]
    #[test]
    fn wait_child_with_timeout_kills_stalled_process() {
        use std::os::windows::process::CommandExt;
        let mut child = Command::new("cmd")
            .creation_flags(0x08000000)
            .args(["/C", "ping -n 6 127.0.0.1 >nul"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let err = wait_child_with_timeout(&mut child, Duration::from_millis(200)).unwrap_err();
        assert!(err.contains("시간 초과"), "{err}");
    }
}

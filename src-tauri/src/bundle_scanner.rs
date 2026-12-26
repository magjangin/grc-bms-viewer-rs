use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use crate::grc_parser;
use crate::jackets::ListRow;
use crate::models::{ChartSlot, ParsedChart, SongEntry};
use crate::titles::{self, NameTable};
use crate::unity_bundle::{
    AssetValue, SerializedFile, UnityBundle, CLASS_AUDIO_CLIP, CLASS_MONO_BEHAVIOUR,
    CLASS_TEXTURE2D, CLASS_TEXT_ASSET,
};

pub const DEFAULT_HWA_GAME_ROOT: &str = r"H:\GUNVOLT RECORDS Cychronicle hwa";
pub const DEFAULT_STEAM_GAME_ROOT: &str = r"H:\steam\steamapps\common\GUNVOLT RECORDS Cychronicle";

pub fn get_default_game_root() -> String {
    if Path::new(DEFAULT_HWA_GAME_ROOT).is_dir() {
        DEFAULT_HWA_GAME_ROOT.to_string()
    } else {
        DEFAULT_STEAM_GAME_ROOT.to_string()
    }
}

/// 사용자가 하위 폴더(`StandaloneWindows64` 등)를 선택해도 게임 루트를 추정
pub fn normalize_game_root(input: Option<&str>) -> String {
    let raw = input.unwrap_or("").trim();
    if raw.is_empty() {
        return get_default_game_root();
    }
    let p = PathBuf::from(raw);
    if p.join("GUNVOLT_RECORDS_Cychronicle_Data").is_dir() || p.join("DataAddon").is_dir() {
        return p.to_string_lossy().to_string();
    }
    // StreamingAssets\aa\StandaloneWindows64 를 선택한 경우 위로 거슬러 올라가 확인
    for anc in p.ancestors().skip(1).take(4) {
        if anc.join("GUNVOLT_RECORDS_Cychronicle_Data").is_dir() || anc.join("DataAddon").is_dir() {
            return anc.to_string_lossy().to_string();
        }
    }
    raw.to_string()
}

const MAX_SCAN_DEPTH: usize = 16;

fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        s.get(prefix.len()..)
    } else {
        None
    }
}

fn strip_suffix_ascii_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let start = s.len().checked_sub(suffix.len())?;
    let tail = s.get(start..)?;
    if tail.eq_ignore_ascii_case(suffix) {
        s.get(..start)
    } else {
        None
    }
}

fn collect_bundles_recursive(
    dir: &Path,
    out: &mut Vec<(PathBuf, bool)>,
    is_addon: bool,
    depth: usize,
) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_bundles_recursive(&path, out, is_addon, depth + 1);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("bundle"))
            .unwrap_or(false)
        {
            out.push((path, is_addon));
        }
    }
}

fn strip_difficulty_suffix(name: &str) -> (&str, &'static str, u8) {
    for (suffix, label, rank) in [
        ("_EASY", "EASY", 0u8),
        ("_NORMAL", "NORMAL", 1u8),
        ("_HARD", "HARD", 2u8),
        ("_EXPART", "EXPART", 3u8),
        ("_EXPERT", "EXPERT", 3u8),
    ] {
        if let Some(stem) = strip_suffix_ascii_ci(name, suffix) {
            return (stem, label, rank);
        }
    }
    (name, "DEFAULT", 4u8)
}

struct BundleScanChunk {
    charts: Vec<(String, String, String, bool)>, // (song_id, chart_name, bundle_path, is_addon)
    musics: Vec<(String, String)>,               // (name, bundle_path)
    covers: Vec<(String, String, String)>,       // (key, bundle_path, asset_name)
    audios: Vec<(String, String, String)>,       // (key, bundle_path, asset_name)
    names: Vec<NameTable>,
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn scan_single_bundle(path: &Path, is_addon: bool) -> BundleScanChunk {
    let mut chunk = BundleScanChunk {
        charts: Vec::new(),
        musics: Vec::new(),
        covers: Vec::new(),
        audios: Vec::new(),
        names: Vec::new(),
    };

    let Ok(bundle) = UnityBundle::open_assets_only(path) else {
        return chunk;
    };
    let Some(entry) = bundle.main_assets_entry() else {
        return chunk;
    };
    let Some(bytes) = bundle.entry_bytes(entry) else {
        return chunk;
    };
    let Ok(sf) = SerializedFile::parse(bytes) else {
        return chunk;
    };

    let path_str = path.to_string_lossy().to_string();

    for obj in &sf.objects {
        match obj.class_id {
            CLASS_TEXT_ASSET => {
                let Ok(val) = sf.read_object(obj) else {
                    continue;
                };
                let Some(name) = val.get("m_Name").and_then(AssetValue::as_str) else {
                    continue;
                };
                let Some(script) = val.get("m_Script").and_then(AssetValue::as_text_bytes) else {
                    continue;
                };
                if script.len() < 10 {
                    continue;
                }
                let head_slice = &script[..script.len().min(512)];
                if contains_bytes(head_slice, b"\"allNoteData\"") {
                    let (song_id, _, _) = strip_difficulty_suffix(name);
                    chunk.charts.push((
                        song_id.to_string(),
                        name.to_string(),
                        path_str.clone(),
                        is_addon,
                    ));
                } else if contains_bytes(head_slice, b"\"bpmMap\"") {
                    chunk.musics.push((name.to_string(), path_str.clone()));
                }
            }
            CLASS_TEXTURE2D => {
                let Some(name) = sf.read_object_name(obj) else {
                    continue;
                };
                if let Some(raw_key) = strip_prefix_ascii_ci(&name, "ArtWork_") {
                    if !raw_key.is_empty() {
                        let key = strip_suffix_ascii_ci(raw_key, "_Local")
                            .filter(|s| !s.is_empty())
                            .unwrap_or(raw_key);
                        chunk
                            .covers
                            .push((key.to_string(), path_str.clone(), name));
                    }
                }
            }
            CLASS_AUDIO_CLIP => {
                let Some(name) = sf.read_object_name(obj) else {
                    continue;
                };
                if let Some(key) = strip_prefix_ascii_ci(&name, "PCD_RHYTHM_") {
                    if !key.is_empty() {
                        chunk
                            .audios
                            .push((key.to_string(), path_str.clone(), name));
                    }
                }
            }
            CLASS_MONO_BEHAVIOUR => chunk.names.extend(titles::collect(&sf, obj)),
            _ => {}
        }
    }

    chunk
}

/// 긴 판(`_FULL`)은 자켓과 음원을 짧은 판과 같이 쓴다. 음원 파일이 원래 전곡 길이라 짧은 판이 앞부분만 쓴다.
fn find_with_short_id(
    assets: &HashMap<String, (String, String)>,
    key_lower: &str,
) -> Option<(String, String)> {
    assets
        .get(key_lower)
        .or_else(|| assets.get(key_lower.strip_suffix("_full")?))
        .cloned()
}

pub fn scan_songs(game_root: &Path) -> Result<(Vec<SongEntry>, usize), String> {
    if !game_root.is_dir() {
        return Err(format!(
            "게임 폴더가 존재하지 않습니다: {}",
            game_root.display()
        ));
    }

    let mut bundle_files: Vec<(PathBuf, bool)> = Vec::new();
    let aa_dir = game_root
        .join("GUNVOLT_RECORDS_Cychronicle_Data")
        .join("StreamingAssets")
        .join("aa")
        .join("StandaloneWindows64");
    if aa_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(&aa_dir) {
            let mut aa_paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            aa_paths.sort();
            for p in aa_paths {
                if p.is_file()
                    && p.extension()
                        .and_then(|x| x.to_str())
                        .map(|x| x.eq_ignore_ascii_case("bundle"))
                        .unwrap_or(false)
                {
                    bundle_files.push((p, false));
                }
            }
        }
    }

    let addon_dir = game_root.join("DataAddon");
    if addon_dir.is_dir() {
        collect_bundles_recursive(&addon_dir, &mut bundle_files, true, 0);
    }

    // 루트 자체가 번들 폴더인 경우 폴백
    if bundle_files.is_empty() {
        collect_bundles_recursive(game_root, &mut bundle_files, false, 0);
    }

    let bundle_count = bundle_files.len();
    if bundle_count == 0 {
        return Ok((Vec::new(), 0));
    }

    let chunks: Vec<BundleScanChunk> = bundle_files
        .par_iter()
        .map(|(path, is_addon)| scan_single_bundle(path, *is_addon))
        .collect();

    let mut music_bundles: HashMap<String, String> = HashMap::new();
    let mut cover_bundles: HashMap<String, (String, String)> = HashMap::new();
    let mut audio_bundles: HashMap<String, (String, String)> = HashMap::new();
    let mut grouped_charts: HashMap<String, (String, bool, Vec<(String, String)>)> = HashMap::new();

    let mut names = Vec::new();
    for ch in chunks {
        names.extend(ch.names);
        for (name, path) in ch.musics {
            music_bundles.insert(name.to_ascii_lowercase(), path);
        }
        for (key, path, asset) in ch.covers {
            cover_bundles
                .entry(key.to_ascii_lowercase())
                .or_insert((path, asset));
        }
        for (key, path, asset) in ch.audios {
            audio_bundles
                .entry(key.to_ascii_lowercase())
                .or_insert((path, asset));
        }
        for (song_id, chart_name, path, is_addon) in ch.charts {
            let key = song_id.to_ascii_lowercase();
            let entry = grouped_charts
                .entry(key)
                .or_insert_with(|| (song_id, is_addon, Vec::new()));
            entry.1 = entry.1 || is_addon;
            entry.2.push((chart_name, path));
        }
    }

    let mut songs: Vec<SongEntry> = grouped_charts
        .into_iter()
        .map(|(key_lower, (song_id, is_addon, mut raw_charts))| {
            let music_bundle = music_bundles.get(&key_lower).cloned();

            let cover = find_with_short_id(&cover_bundles, &key_lower);
            let audio = find_with_short_id(&audio_bundles, &key_lower);

            raw_charts.sort_by(|a, b| {
                let (_, _, ra) = strip_difficulty_suffix(&a.0);
                let (_, _, rb) = strip_difficulty_suffix(&b.0);
                ra.cmp(&rb)
                    .then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))
            });

            let slots: Vec<ChartSlot> = raw_charts
                .into_iter()
                .map(|(chart_name, bundle_path)| {
                    let (_, diff_label, _) = strip_difficulty_suffix(&chart_name);
                    ChartSlot {
                        name: chart_name,
                        difficulty_label: diff_label.to_string(),
                        bundle_path,
                        music_data_bundle_path: music_bundle.clone(),
                    }
                })
                .collect();

            let primary_bundle = slots
                .first()
                .map(|s| s.bundle_path.clone())
                .unwrap_or_default();

            let (cover_bundle_path, cover_asset_name) = match cover {
                Some((bp, an)) => (Some(bp), Some(an)),
                None => (None, None),
            };
            let (audio_bundle_path, audio_asset_name) = match audio {
                Some((bp, an)) => (Some(bp), Some(an)),
                None => (None, None),
            };

            SongEntry {
                id: song_id.clone(),
                title: song_id,
                bundle_path: primary_bundle,
                charts: slots,
                has_cover: cover_bundle_path.is_some(),
                has_audio: audio_bundle_path.is_some(),
                has_music_data: music_bundle.is_some(),
                cover_bundle_path,
                cover_asset_name,
                audio_bundle_path,
                audio_asset_name,
                is_addon,
                row: ListRow::default(),
            }
        })
        .collect();
    titles::apply(&mut songs, names);

    songs.sort_by(|a, b| {
        a.title
            .to_ascii_lowercase()
            .cmp(&b.title.to_ascii_lowercase())
    });

    Ok((songs, bundle_count))
}

fn read_text_assets_pair(
    bundle_path: &Path,
    first_name: &str,
    second_name: Option<&str>,
) -> Result<(Option<String>, Option<String>), String> {
    let bundle = UnityBundle::open_assets_only(bundle_path)?;
    let entry = bundle
        .main_assets_entry()
        .ok_or_else(|| format!("SerializedFile 엔트리를 찾지 못했습니다: {}", bundle_path.display()))?;
    let bytes = bundle
        .entry_bytes(entry)
        .ok_or_else(|| format!("번들 엔트리 바이트 읽기 실패: {}", bundle_path.display()))?;
    let sf = SerializedFile::parse(bytes)?;

    let mut first = None;
    let mut second = None;
    for obj in sf.objects_of_class(CLASS_TEXT_ASSET) {
        if first.is_some() && (second_name.is_none() || second.is_some()) {
            break;
        }
        let Some(name) = sf.read_object_name(obj) else {
            continue;
        };
        let match_first = first.is_none() && name.eq_ignore_ascii_case(first_name);
        let match_second = second.is_none()
            && second_name.is_some_and(|target2| name.eq_ignore_ascii_case(target2));
        if !match_first && !match_second {
            continue;
        }
        let Ok(val) = sf.read_object(obj) else {
            continue;
        };
        if let Some(script) = val.get("m_Script").and_then(AssetValue::as_text_bytes) {
            let text = String::from_utf8_lossy(script).to_string();
            if match_first && match_second {
                first = Some(text.clone());
                second = Some(text);
            } else if match_first {
                first = Some(text);
            } else {
                second = Some(text);
            }
        }
    }
    Ok((first, second))
}

pub fn read_text_asset(bundle_path: &Path, asset_name: &str) -> Result<Option<String>, String> {
    let (first, _) = read_text_assets_pair(bundle_path, asset_name, None)?;
    Ok(first)
}

pub fn load_chart(song: &SongEntry, slot: &ChartSlot) -> Result<ParsedChart, String> {
    let music_path = slot
        .music_data_bundle_path
        .as_deref()
        .filter(|mp| !mp.is_empty());
    let same_bundle = music_path
        .map(|mp| mp.eq_ignore_ascii_case(&slot.bundle_path))
        .unwrap_or(false);

    let (notes_opt, music_json) = if same_bundle {
        read_text_assets_pair(Path::new(&slot.bundle_path), &slot.name, Some(&song.id))?
    } else {
        let notes = read_text_asset(Path::new(&slot.bundle_path), &slot.name)?;
        let music = match music_path {
            Some(mp) => match read_text_asset(Path::new(mp), &song.id) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("[WARN] 음악 데이터 번들 읽기 실패 ({mp}): {e}");
                    None
                }
            },
            None => None,
        };
        (notes, music)
    };

    let notes_json =
        notes_opt.ok_or_else(|| format!("GRC 차트 '{}'를 찾을 수 없습니다.", slot.name))?;

    grc_parser::parse(&song.id, &slot.name, music_json.as_deref(), &notes_json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_ci_helpers_handle_multibyte_utf8_without_panicking() {
        assert_eq!(strip_prefix_ascii_ci("한글텍스처", "ArtWork_"), None);
        assert_eq!(strip_prefix_ascii_ci("artwork_가나다", "ArtWork_"), Some("가나다"));
        assert_eq!(strip_suffix_ascii_ci("가나다_local", "_Local"), Some("가나다"));
        assert_eq!(strip_suffix_ascii_ci("곡", "_Local"), None);
        assert_eq!(strip_prefix_ascii_ci("pcd_rhythm_곡1", "PCD_RHYTHM_"), Some("곡1"));
        assert_eq!(strip_difficulty_suffix("곡1_expert"), ("곡1", "EXPERT", 3));
        assert_eq!(strip_difficulty_suffix("곡1_EXPART"), ("곡1", "EXPART", 3));
    }

    #[test]
    fn full_version_uses_short_version_assets() {
        let asset = |name: &str| ("a.bundle".to_string(), name.to_string());
        let assets = HashMap::from([
            ("gv3_004".to_string(), asset("short")),
            ("gv3_009".to_string(), asset("short")),
            ("gv3_009_full".to_string(), asset("own")),
        ]);
        let find = |id| find_with_short_id(&assets, id).map(|(_, name)| name);
        assert_eq!(find("gv3_004_full").as_deref(), Some("short"));
        assert_eq!(find("gv3_009_full").as_deref(), Some("own"));
        assert_eq!(find("gv9_999_full"), None);
    }
}

mod bms_exporter;
mod bundle_scanner;
mod ffmpeg_runner;
mod grc_parser;
mod jackets;
mod media_exporter;
mod models;
mod texture_png;
mod titles;
mod unity_bundle;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use tauri::{AppHandle, Emitter, Manager, State};

use models::{
    ChartViewItem, ExtractBatchResult, ExtractOptions, IndexResponse, SongDetailResponse, SongEntry,
};

struct AppState {
    songs_by_id: Mutex<HashMap<String, SongEntry>>,
    scan_gen: AtomicU64,
}

#[tauri::command(async)]
fn get_default_paths() -> (String, Option<String>) {
    let ff = ffmpeg_runner::find().map(|p| p.to_string_lossy().to_string());
    (bundle_scanner::get_default_game_root(), ff)
}

#[tauri::command]
async fn load_library(
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<IndexResponse, String> {
    let root_str = bundle_scanner::normalize_game_root(path.as_deref());
    let gen = state.scan_gen.fetch_add(1, Ordering::AcqRel) + 1;
    let root_clone = root_str.clone();

    let (songs, bundle_count, duration_ms) = tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        let dir = PathBuf::from(&root_clone);
        let (songs, bundle_count) = bundle_scanner::scan_songs(&dir)?;
        let elapsed = started.elapsed().as_millis();
        Ok::<_, String>((songs, bundle_count, elapsed))
    })
    .await
    .map_err(|e| format!("인덱싱 스레드 오류: {e}"))??;

    let total_songs = songs.len();
    let total_charts: usize = songs.iter().map(|s| s.charts.len()).sum();
    let addon_songs = songs.iter().filter(|s| s.is_addon).count();

    // 더 최신 스캔이 시작됐으면 오래된 스캔 결과로 백엔드 상태를 덮어쓰지 않는다.
    if state.scan_gen.load(Ordering::Acquire) == gen {
        let mut map = state
            .songs_by_id
            .lock()
            .map_err(|_| "내부 상태 잠금이 손상되었습니다.".to_string())?;
        if state.scan_gen.load(Ordering::Acquire) == gen {
            map.clear();
            for s in &songs {
                map.insert(s.id.clone(), s.clone());
            }
        }
    }

    Ok(IndexResponse {
        game_root: root_str,
        bundle_count,
        total_songs,
        total_charts,
        addon_songs,
        duration_ms,
        songs,
    })
}

#[tauri::command]
async fn load_song_detail(
    state: State<'_, AppState>,
    id: String,
) -> Result<SongDetailResponse, String> {
    let song = {
        let map = state
            .songs_by_id
            .lock()
            .map_err(|_| "내부 상태 잠금이 손상되었습니다.".to_string())?;
        map.get(&id)
            .cloned()
            .ok_or_else(|| format!("곡을 찾을 수 없습니다: {id}"))?
    };

    tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();

        let cover_data_url = song.cover_bundle_path.as_deref().and_then(|bp| {
            media_exporter::extract_cover_png(Path::new(bp), song.cover_asset_name.as_deref())
                .map(|png| media_exporter::cover_to_data_url(&png))
        });

        let mut charts = Vec::with_capacity(song.charts.len());
        let mut chart_errors = Vec::new();
        for slot in &song.charts {
            let parsed = match bundle_scanner::load_chart(&song, slot) {
                Ok(v) => v,
                Err(e) => {
                    chart_errors.push(format!("{}: {e}", slot.name));
                    continue;
                }
            };
            let bms = bms_exporter::to_bms(&parsed, Some(&song.title));
            charts.push(ChartViewItem {
                name: slot.name.clone(),
                difficulty_label: slot.difficulty_label.clone(),
                initial_bpm: parsed.initial_bpm,
                duration_sec: parsed.duration_sec,
                note_count: parsed.notes.len(),
                tap_count: parsed.tap_count(),
                hold_count: parsed.hold_count(),
                flick_count: parsed.flick_count(),
                bpm_change_count: parsed.bpm_events.len().saturating_sub(1),
                max_measure: bms.max_measure,
                channel_counts: bms.channel_counts,
                bms_text: bms.text,
                raw_preview_text: parsed.raw_preview_text,
                bms_warnings: bms.warnings,
            });
        }

        Ok(SongDetailResponse {
            id: song.id,
            cover_data_url,
            charts,
            chart_errors,
            load_ms: started.elapsed().as_millis(),
        })
    })
    .await
    .map_err(|e| format!("곡 로드 스레드 오류: {e}"))?
}

#[tauri::command]
async fn export_songs(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
    output_dir: String,
    options: ExtractOptions,
) -> Result<ExtractBatchResult, String> {
    if output_dir.trim().is_empty() {
        return Err("출력 폴더 경로를 지정하세요.".into());
    }
    let songs: Vec<SongEntry> = {
        let map = state
            .songs_by_id
            .lock()
            .map_err(|_| "내부 상태 잠금이 손상되었습니다.".to_string())?;
        let mut seen = HashSet::new();
        ids.iter()
            .filter(|id| seen.insert(id.as_str()))
            .filter_map(|u| map.get(u).cloned())
            .collect()
    };
    if songs.is_empty() {
        return Err("추출할 곡이 없습니다.".into());
    }
    let out_path = PathBuf::from(output_dir.trim());

    tauri::async_runtime::spawn_blocking(move || {
        media_exporter::export_batch_with_progress(&songs, &out_path, &options, |p| {
            let _ = app.emit("export-progress", p);
        })
    })
    .await
    .map_err(|e| format!("추출 스레드 오류: {e}"))
}

#[tauri::command(async)]
fn save_text_file(path: String, content: String) -> Result<usize, String> {
    let target = path.trim();
    if target.is_empty() {
        return Err("저장 경로가 비어 있습니다.".into());
    }
    let p = Path::new(target);
    if p.is_dir() {
        return Err("저장 경로가 폴더입니다.".into());
    }
    let bytes = content.as_bytes();
    media_exporter::write_file_atomic(p, bytes)
        .map_err(|e| format!("파일 저장 실패: {e}"))?;
    Ok(bytes.len())
}

#[tauri::command(async)]
fn open_folder(path: String) -> Result<(), String> {
    let p = Path::new(path.trim());
    if !p.is_dir() {
        return Err(format!("폴더가 존재하지 않습니다: {path}"));
    }
    Command::new("explorer")
        .arg(p)
        .spawn()
        .map_err(|e| format!("탐색기 실행 실패: {e}"))?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            songs_by_id: Mutex::new(HashMap::new()),
            scan_gen: AtomicU64::new(0),
        })
        .register_asynchronous_uri_scheme_protocol(jackets::SCHEME, {
            let loader = jackets::JacketLoader::new("grc");
            move |context, request, responder| {
                let state = context.app_handle().state::<AppState>();
                jackets::serve(&loader, &request, responder, |id| {
                    let songs = state.songs_by_id.lock().unwrap_or_else(|e| e.into_inner());
                    songs.get(id)?.row.jacket.clone()
                });
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_default_paths,
            load_library,
            load_song_detail,
            export_songs,
            save_text_file,
            open_folder
        ])
        .run(tauri::generate_context!())
        .expect("GRC BMS Viewer RS 실행 중 오류가 발생했습니다.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BpmEvent, NoteKind, ParsedChart, ParsedNote};

    #[test]
    fn test_grc_json_parser_and_bms_export() {
        let music_json = r#"{
            "id": 1,
            "bpmMap": [
                { "startSample": 0, "setBPM": 140.0 },
                { "startSample": 96000, "setBPM": 175.0 }
            ]
        }"#;
        let notes_json = r#"{
            "allNoteData": [
                { "perfectSample": 0, "laneLeftRightID": 0, "subLaneID": 0, "noteTypeID": 0, "slideEndFlickDirection": 9 },
                { "perfectSample": 24000, "laneLeftRightID": 0, "subLaneID": 1, "noteTypeID": 1, "slideEndFlickDirection": 9,
                  "connectNodeDataArray": [ { "perfectSample": 72000 } ] },
                { "perfectSample": 48000, "laneLeftRightID": 1, "subLaneID": 2, "noteTypeID": 2, "slideEndFlickDirection": 1 }
            ]
        }"#;

        let chart = grc_parser::parse("grc_001", "grc_001_HARD", Some(music_json), notes_json)
            .expect("GRC JSON 파싱 성공해야 함");
        assert_eq!(chart.initial_bpm, 140.0);
        assert_eq!(chart.bpm_events.len(), 2);
        assert_eq!(chart.notes.len(), 3);
        assert_eq!(chart.tap_count(), 1);
        assert_eq!(chart.hold_count(), 1);
        assert_eq!(chart.flick_count(), 1);

        let bms = bms_exporter::to_bms(&chart, Some("GRC Test Song"));
        assert!(bms.text.contains("#TITLE GRC Test Song [grc_001_HARD]"));
        assert!(bms.text.contains("#SUBTITLE Grc"));
        assert!(bms.text.contains("#BPM 140"));
        assert!(bms.text.contains("#BPM01 175"));
        assert!(bms.text.contains("#BMSEDITER_PROFILE gunvolt"));
        assert!(bms.text.contains("#WAV01 tap.wav"));
        assert!(bms.text.contains("#WAV02 hold_start.wav"));
        assert!(bms.text.contains("#WAV03 flick.wav"));
        assert!(bms.text.contains("#WAV19 hold_end.wav"));
        assert!(bms.text.contains("16:"));
        assert!(bms.text.contains("11:"));
        assert!(bms.text.contains("18:"));
        assert!(bms.text.contains("08:"));
    }

    #[test]
    fn test_parsed_chart_counts_and_channel_mapping() {
        let notes = vec![
            ParsedNote {
                time_sec: 0.0,
                end_time_sec: 0.0,
                measure_beat: 0.0,
                end_measure_beat: 0.0,
                lane_index: 0,
                lane_name: "L0".into(),
                kind: NoteKind::Tap,
            },
            ParsedNote {
                time_sec: 0.5,
                end_time_sec: 1.5,
                measure_beat: 0.25,
                end_measure_beat: 0.75,
                lane_index: 1,
                lane_name: "L1".into(),
                kind: NoteKind::Hold,
            },
        ];
        let chart = ParsedChart {
            song_id: "grc_001".into(),
            chart_name: "Hard".into(),
            initial_bpm: 140.0,
            duration_sec: 2.0,
            lane_names: vec!["L0".into(), "L1".into()],
            notes,
            bpm_events: vec![BpmEvent {
                time_sec: 0.0,
                measure_beat: 0.0,
                bpm: 140.0,
            }],
            raw_preview_text: "raw".into(),
        };

        assert_eq!(chart.tap_count(), 1);
        assert_eq!(chart.hold_count(), 1);

        let bms = bms_exporter::to_bms(&chart, Some("GRC Test Song"));
        assert!(bms.text.contains("#TITLE GRC Test Song [Hard]"));
        assert!(bms.text.contains("#BPM 140"));
        assert!(bms.text.contains("#00016:01"));
        assert!(bms.text.contains("#00011:00020019"));
    }

    #[test]
    fn test_real_grc_game_folder_scan_and_decode() {
        let root_str = bundle_scanner::get_default_game_root();
        let root = Path::new(&root_str);
        if !root.is_dir() {
            println!("Skipping real GRC test: directory not found ({root_str})");
            return;
        }

        let t0 = Instant::now();
        let (songs, bundle_count) = bundle_scanner::scan_songs(root).unwrap();
        let elapsed_ms = t0.elapsed().as_millis();
        let total_charts: usize = songs.iter().map(|s| s.charts.len()).sum();
        let cover_cnt = songs.iter().filter(|s| s.has_cover).count();
        let audio_cnt = songs.iter().filter(|s| s.has_audio).count();
        let addon_cnt = songs.iter().filter(|s| s.is_addon).count();

        println!(
            "[GRC RS 실측] 경로: {root_str}\n  번들 {}개 스캔 → 총 {}곡 (Addon {}곡), 차트 {}개, 커버 {}곡, 음원 {}곡 — {} ms",
            bundle_count,
            songs.len(),
            addon_cnt,
            total_charts,
            cover_cnt,
            audio_cnt,
            elapsed_ms
        );
        assert!(!songs.is_empty(), "GRC 곡이 1곡 이상 발견되어야 합니다.");
        assert!(total_charts >= songs.len(), "차트 수가 곡 수 이상이어야 합니다.");

        let sample = songs
            .iter()
            .find(|s| s.has_cover && s.has_audio && s.has_music_data && !s.charts.is_empty())
            .or_else(|| songs.first())
            .expect("샘플 곡 없음");

        let t1 = Instant::now();
        let chart = bundle_scanner::load_chart(sample, &sample.charts[0]).unwrap();
        let bms = bms_exporter::to_bms(&chart, Some(&sample.title));
        assert!(bms.text.contains("#TITLE"));
        assert!(bms.text.contains("#BMSEDITER_PROFILE gunvolt"));

        let cover_len = sample
            .cover_bundle_path
            .as_deref()
            .and_then(|bp| {
                media_exporter::extract_cover_png(Path::new(bp), sample.cover_asset_name.as_deref())
            })
            .map(|b| b.len())
            .unwrap_or(0);

        let audio_len = sample
            .audio_bundle_path
            .as_deref()
            .and_then(|bp| {
                media_exporter::extract_audio_fsb(Path::new(bp), sample.audio_asset_name.as_deref())
            })
            .map(|b| b.len())
            .unwrap_or(0);

        println!(
            "[GRC RS 샘플] '{}' / '{}' (BPM {}, 노트 {}, 탭 {}, 홀드 {}, 플릭 {}, BMS {}바이트, 커버 PNG {}바이트, 오디오 FSB5 {}바이트) — {} ms",
            sample.title,
            sample.charts[0].name,
            chart.initial_bpm,
            chart.notes.len(),
            chart.tap_count(),
            chart.hold_count(),
            chart.flick_count(),
            bms.text.len(),
            cover_len,
            audio_len,
            t1.elapsed().as_millis()
        );
        assert!(bms.text.len() > 100);
        if sample.has_cover {
            assert!(cover_len > 0, "커버 PNG 디코딩 실패: {}", sample.id);
        }
        if sample.has_audio {
            assert!(audio_len > 0, "오디오 FSB5 추출 실패: {}", sample.id);
        }
    }
}

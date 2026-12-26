use serde::Deserialize;

use crate::models::{BpmEvent, NoteKind, ParsedChart, ParsedNote};

/// GUNVOLT RECORDS Cychronicle (GRC) FairyNoteData JSON 파서 (48000 Hz 샘플 시계)
pub const SAMPLE_RATE: f64 = 48000.0;

#[derive(Debug, Deserialize)]
struct JsonMusicData {
    #[serde(default, rename = "bpmMap", alias = "BpmMap")]
    bpm_map: Option<Vec<JsonBpmEntry>>,
}

#[derive(Debug, Clone, Deserialize)]
struct JsonBpmEntry {
    #[serde(default, rename = "startSample", alias = "StartSample")]
    start_sample: i64,
    #[serde(default, rename = "setBPM", alias = "SetBPM", alias = "setBpm")]
    set_bpm: f64,
}

#[derive(Debug, Deserialize)]
struct JsonNoteArray {
    #[serde(default, rename = "allNoteData", alias = "AllNoteData")]
    all_note_data: Option<Vec<JsonNote>>,
}

fn default_flick_dir() -> i32 {
    9
}

#[derive(Debug, Deserialize)]
struct JsonNote {
    #[serde(default, rename = "perfectSample", alias = "PerfectSample")]
    perfect_sample: i64,
    #[serde(
        default,
        rename = "laneLeftRightID",
        alias = "LaneLeftRightID",
        alias = "laneLeftRightId"
    )]
    lane_left_right_id: i32,
    #[serde(default, rename = "subLaneID", alias = "SubLaneID", alias = "subLaneId")]
    sub_lane_id: i32,
    #[serde(
        default = "default_flick_dir",
        rename = "slideEndFlickDirection",
        alias = "SlideEndFlickDirection"
    )]
    slide_end_flick_direction: i32,
    #[serde(
        default,
        rename = "connectNodeDataArray",
        alias = "ConnectNodeDataArray"
    )]
    connect_node_data_array: Option<Vec<JsonNote>>,
}

fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

pub fn parse(
    song_id: &str,
    chart_name: &str,
    music_json: Option<&str>,
    notes_json: &str,
) -> Result<ParsedChart, String> {
    let music: Option<JsonMusicData> = match music_json {
        Some(raw) if !raw.trim().is_empty() => serde_json::from_str(strip_bom(raw))
            .map_err(|e| format!("JsonMusicData 파싱 실패 ({song_id}): {e}"))?,
        _ => None,
    };

    let note_wrap: JsonNoteArray = serde_json::from_str(strip_bom(notes_json))
        .map_err(|e| format!("JsonNoteArray 파싱 실패 ({chart_name}): {e}"))?;

    let mut raw_bpms: Vec<JsonBpmEntry> = music
        .and_then(|m| m.bpm_map)
        .unwrap_or_default()
        .into_iter()
        .filter(|b| b.set_bpm.is_finite() && b.set_bpm > 0.0)
        .collect();
    raw_bpms.sort_by_key(|b| b.start_sample);

    if raw_bpms.is_empty() {
        raw_bpms.push(JsonBpmEntry {
            start_sample: 0,
            set_bpm: 120.0,
        });
    }

    let initial_bpm = raw_bpms[0].set_bpm;
    let mut bpm_events = Vec::with_capacity(raw_bpms.len());
    let mut acc_beat = 0.0_f64;

    for i in 0..raw_bpms.len() {
        let t = raw_bpms[i].start_sample as f64 / SAMPLE_RATE;
        if i > 0 {
            let dt = (raw_bpms[i].start_sample as f64 - raw_bpms[i - 1].start_sample as f64)
                / SAMPLE_RATE;
            let next_beat = acc_beat + dt * (raw_bpms[i - 1].set_bpm / 240.0);
            if next_beat.is_finite() {
                acc_beat = next_beat;
            }
        }
        bpm_events.push(BpmEvent {
            time_sec: t,
            measure_beat: acc_beat,
            bpm: raw_bpms[i].set_bpm,
        });
    }

    // 마디 0 = 첫 bpmMap 항목의 startSample. 그보다 앞선 노트는 첫 BPM으로 역외삽해 음수 마디가 되며,
    // BMS 출력 시 정수 마디 리드인으로 보정한다 (0으로 잘라 붙이지 않는다).
    let time_to_measure_beat = |sec: f64| -> f64 {
        let mut idx = 0usize;
        for (i, ev) in bpm_events.iter().enumerate().skip(1) {
            if ev.time_sec <= sec {
                idx = i;
            } else {
                break;
            }
        }
        let ev = &bpm_events[idx];
        ev.measure_beat + (sec - ev.time_sec) * (ev.bpm / 240.0)
    };

    let lane_names: Vec<String> = ["L0", "L1", "L2", "L3", "R0", "R1", "R2", "R3"]
        .iter()
        .map(|s| (*s).to_string())
        .collect();

    let mut notes = Vec::new();
    for n in note_wrap.all_note_data.unwrap_or_default() {
        let start_sec = n.perfect_sample as f64 / SAMPLE_RATE;
        let mut end_sec = start_sec;
        if let Some(conn) = &n.connect_node_data_array {
            if let Some(max_sample) = conn.iter().map(|c| c.perfect_sample).max() {
                if max_sample > n.perfect_sample {
                    end_sec = max_sample as f64 / SAMPLE_RATE;
                }
            }
        }

        let sub = n.sub_lane_id.clamp(0, 3);
        let lane_idx = (if n.lane_left_right_id == 0 { 0 } else { 4 }) + sub;
        let kind = if end_sec > start_sec + 0.001 {
            NoteKind::Hold
        } else if n.slide_end_flick_direction != 9 {
            NoteKind::Flick
        } else {
            NoteKind::Tap
        };

        notes.push(ParsedNote {
            time_sec: start_sec,
            end_time_sec: end_sec,
            measure_beat: time_to_measure_beat(start_sec),
            end_measure_beat: time_to_measure_beat(end_sec),
            lane_index: lane_idx,
            lane_name: lane_names[lane_idx as usize].clone(),
            kind,
        });
    }

    notes.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
    let duration_sec = notes
        .iter()
        .map(|n| n.end_time_sec)
        .fold(0.0_f64, f64::max);

    let preview = match notes_json.char_indices().nth(12000) {
        None => notes_json.to_string(),
        Some((cut, _)) => format!("{}\n... (생략됨)", &notes_json[..cut]),
    };

    Ok(ParsedChart {
        song_id: song_id.to_string(),
        chart_name: chart_name.to_string(),
        initial_bpm,
        duration_sec,
        lane_names,
        notes,
        bpm_events,
        raw_preview_text: preview,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_bom_invalid_bpm_and_large_sample_span() {
        let music = "\u{feff}{\"bpmMap\":[{\"startSample\":-2147483648,\"setBPM\":0.0},{\"startSample\":-48000,\"setBPM\":-10.0}]}";
        let notes = "\u{feff}{\"allNoteData\":[{\"perfectSample\":0,\"laneLeftRightID\":0,\"subLaneID\":0}]}";
        let chart = parse("s", "s_EASY", Some(music), notes).unwrap();
        assert_eq!(chart.initial_bpm, 120.0);
        assert_eq!(chart.bpm_events.len(), 1);

        let music2 = r#"{"bpmMap":[{"startSample":-2147483648,"setBPM":120.0},{"startSample":2147483647,"setBPM":150.0}]}"#;
        let chart2 = parse("s", "s_EASY", Some(music2), notes).unwrap();
        assert_eq!(chart2.bpm_events.len(), 2);
        assert!(chart2.bpm_events[1].measure_beat.is_finite());
        assert!(chart2.bpm_events[1].measure_beat > 0.0);
    }

    #[test]
    fn truncates_multibyte_preview_on_char_boundary() {
        let pad = "가".repeat(12050);
        let notes = format!(r#"{{"allNoteData":[],"extra":"{pad}"}}"#);
        let chart = parse("s", "s_EASY", None, &notes).unwrap();
        assert!(chart.raw_preview_text.ends_with("\n... (생략됨)"));
        let prefix = chart
            .raw_preview_text
            .strip_suffix("\n... (생략됨)")
            .unwrap();
        assert_eq!(prefix.chars().count(), 12000);
    }
}

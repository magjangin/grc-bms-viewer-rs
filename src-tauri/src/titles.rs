//! 게임의 언어 표 `MusicNameTable`에서 곡 제목을 읽는다. 키 목록(`GV1_001_NAME` → 번호)과 언어마다의 글(번호 → 제목)이
//! 서로 다른 번들에 나뉘어 있어, 번들을 훑는 동안 모아 두었다가 끝나고 맞춘다.

use std::collections::HashMap;

use crate::jackets::{some_text, JacketRef, ListRow, SongInfo};
use crate::models::SongEntry;
use crate::unity_bundle::{AssetValue, ObjectInfo, SerializedFile};

/// 앞에 있는 언어의 제목부터 쓴다.
const LANGUAGES: [&str; 3] = ["ko", "ja", "en"];

/// 언어 표 조각. 언어 이름이 없으면 키 목록이다.
pub struct NameTable {
    language: Option<String>,
    texts: Vec<(i64, String)>,
}

/// MonoBehaviour가 언어 표이면 읽는다. 수가 많으므로 이름만 먼저 본다(머리말 28바이트 뒤가 이름).
pub fn collect(file: &SerializedFile<'_>, object: &ObjectInfo) -> Option<NameTable> {
    if !file
        .object_bytes(object)?
        .get(32..)?
        .starts_with(b"MusicNameTable")
    {
        return None;
    }
    let table = file.read_object(object).ok()?;
    let read = |list: &str, text: &str| -> Option<Vec<(i64, String)>> {
        let AssetValue::Array(items) = table.get(list)?.get("Array")? else {
            return None;
        };
        Some(
            items
                .iter()
                .filter_map(|x| {
                    Some((x.get("m_Id")?.as_i64()?, x.get(text)?.as_str()?.to_string()))
                })
                .collect(),
        )
    };
    if let Some(texts) = read("m_Entries", "m_Key") {
        return Some(NameTable {
            language: None,
            texts,
        });
    }
    let language = table
        .get("m_LocaleId")?
        .get("m_Code")?
        .as_str()?
        .to_lowercase();
    Some(NameTable {
        language: Some(language),
        texts: read("m_TableData", "m_Localized")?,
    })
}

/// 곡 목록에 보일 제목과 자켓을 채운다.
pub fn apply(songs: &mut [SongEntry], tables: Vec<NameTable>) {
    let titles = build(tables);
    for song in songs {
        let jacket = song
            .cover_bundle_path
            .as_ref()
            .zip(song.cover_asset_name.as_ref())
            .map(|(file, asset)| JacketRef::new(file, asset));
        let found = find(&titles, &song.id).map(|title| SongInfo {
            title,
            ..Default::default()
        });
        song.row = ListRow::song(&song.id, &song.title, song.charts.len(), found, jacket);
    }
}

fn build(tables: Vec<NameTable>) -> HashMap<String, String> {
    let mut keys = Vec::new();
    let mut texts: HashMap<String, HashMap<i64, String>> = HashMap::new();
    for table in tables {
        match table.language {
            None => keys.extend(table.texts),
            Some(language) => texts.entry(language).or_default().extend(table.texts),
        }
    }
    keys.iter()
        .filter_map(|(id, key)| {
            let title = LANGUAGES
                .iter()
                .find_map(|language| some_text(texts.get(*language)?.get(id)?))?;
            Some((key.strip_suffix("_NAME")?.to_lowercase(), title))
        })
        .collect()
}

/// 긴 판(`_FULL`)은 표에 없으므로 원래 곡 제목에 표시를 붙인다.
fn find(titles: &HashMap<String, String>, song_id: &str) -> Option<String> {
    let id = song_id.to_lowercase();
    titles
        .get(&id)
        .cloned()
        .or_else(|| Some(format!("{} (FULL)", titles.get(id.strip_suffix("_full")?)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(language: Option<&str>, texts: &[(i64, &str)]) -> NameTable {
        NameTable {
            language: language.map(str::to_string),
            texts: texts
                .iter()
                .map(|(id, text)| (*id, text.to_string()))
                .collect(),
        }
    }

    #[test]
    fn titles_prefer_korean_and_long_versions_reuse_them() {
        let titles = build(vec![
            table(Some("ja"), &[(1, "青"), (2, "日本語だけ")]),
            table(
                None,
                &[
                    (1, "GV1_001_NAME"),
                    (2, "GV1_002_NAME"),
                    (3, "GV1_003_NAME"),
                    (1, "GV1_001_ARTIST"),
                ],
            ),
            table(Some("ko"), &[(1, " 푸른 경계 "), (2, " ")]),
        ]);
        assert_eq!(find(&titles, "GV1_001").as_deref(), Some("푸른 경계"));
        assert_eq!(
            find(&titles, "gv1_001_FULL").as_deref(),
            Some("푸른 경계 (FULL)")
        );
        assert_eq!(find(&titles, "GV1_002").as_deref(), Some("日本語だけ"));
        assert_eq!(find(&titles, "GV1_003"), None);
        assert_eq!(titles.len(), 2);
    }

    #[test]
    fn real_songs_have_titles_and_jackets() {
        let root = crate::bundle_scanner::get_default_game_root();
        let root = std::path::Path::new(&root);
        if !root.is_dir() {
            return;
        }
        let (songs, _) = crate::bundle_scanner::scan_songs(root).unwrap();
        crate::jackets::check_rows(songs.iter().map(|s| &s.row));
        assert!(songs.iter().filter(|s| s.row.title != s.id).count() > 40);
    }
}

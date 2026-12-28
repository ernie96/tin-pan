//! Exports library songs and playlists to standard spreadsheet CSV or JSON format.

use std::io::Write;
use std::path::Path;

use crate::clip::SunoClip;
use crate::error::{Error, Result};
use crate::files::write_whole;

/// A file that couldn't be written, or songs that couldn't be turned into JSON: the system's own words for it.
fn failed(e: impl std::fmt::Display) -> Error {
    Error::api(e.to_string())
}

/// Escapes a CSV field according to RFC 4180: wraps in double quotes if it contains commas, quotes or newlines,
/// and doubles internal double quotes.
fn escape_csv(val: &str) -> String {
    if val.contains(',') || val.contains('"') || val.contains('\n') || val.contains('\r') {
        format!("\"{}\"", val.replace('"', "\"\""))
    } else {
        val.to_string()
    }
}

/// Exports songs to CSV format with a UTF-8 BOM so Excel and spreadsheet apps display international text cleanly.
pub fn export_csv(songs: &[SunoClip], output_path: &Path) -> Result<()> {
    write_whole(output_path, |file| file.write_all(csv(songs).as_bytes())).map_err(failed)
}

fn csv(songs: &[SunoClip]) -> String {
    let mut text = String::from("\u{feff}ID,Title,Status,Model,Duration (sec),Style,Lyrics,Plays,Likes,Public,Trashed,Created,Audio URL\n");

    for song in songs {
        let id = escape_csv(&song.id);
        let title = escape_csv(&song.display_title());
        let status = escape_csv(song.status.as_deref().unwrap_or(""));
        let model = escape_csv(song.model_name.as_deref().unwrap_or(""));
        let dur = song.duration().map(|d| format!("{d:.1}")).unwrap_or_default();
        let style = escape_csv(song.style());
        let lyrics = escape_csv(song.lyrics().unwrap_or(""));
        let plays = song.play_count.to_string();
        let likes = song.upvote_count.to_string();
        let public = if song.is_public { "true" } else { "false" };
        let trashed = if song.is_trashed == Some(true) { "true" } else { "false" };
        let created = escape_csv(
            &song
                .created_at
                .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_default(),
        );
        let audio_url = escape_csv(song.audio_url.as_deref().unwrap_or(""));

        text.push_str(&format!("{id},{title},{status},{model},{dur},{style},{lyrics},{plays},{likes},{public},{trashed},{created},{audio_url}\n"));
    }

    text
}

/// Exports songs as a formatted, human-readable JSON array.
pub fn export_json(songs: &[SunoClip], output_path: &Path) -> Result<()> {
    let text = serde_json::to_string_pretty(songs).map_err(failed)?;
    write_whole(output_path, |file| file.write_all(text.as_bytes())).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_csv_fields_properly() {
        assert_eq!(escape_csv("Hello, World"), "\"Hello, World\"");
        assert_eq!(escape_csv("He said \"Hello\""), "\"He said \"\"Hello\"\"\"");
        assert_eq!(escape_csv("Normal"), "Normal");
    }

    #[test]
    fn a_song_is_one_row_under_the_headings() {
        let song = SunoClip { id: "s1".into(), title: Some("Rain, again".into()), status: Some("complete".into()), is_public: true, ..SunoClip::default() };
        let text = csv(&[song]);
        let rows: Vec<&str> = text.lines().collect();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].starts_with("\u{feff}ID,Title,Status"));
        assert_eq!(rows[1], r#"s1,"Rain, again",complete,,,,,0,0,true,false,,"#);
        assert_eq!(rows[1].replace("Rain, again", "").matches(',').count(), rows[0].matches(',').count());
    }
}

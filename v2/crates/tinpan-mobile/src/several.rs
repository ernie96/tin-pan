//! Several songs at once, as the desktop does with marked songs: download them, move them to the trash,
//! put them in a playlist, or change their titles, styles and visibility together (Batch edit). The app
//! keeps the marks, each list its own, and sends the marked songs (`clips`) with these requests; Download
//! all sends every song of the list.

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{plural, t, tf};
use tinpan_net::{Command, MetadataUpdate};

use crate::{PlaylistsFor, State, plain, saving};

/// The requests handled here.
pub const OPS: [&str; 7] = ["download_many", "download_many_go", "trash_marked", "trash_go", "playlist_marked", "batch_edit_form", "export"];

/// "Title" for one song, "5 songs" for more, to fill the sentences that name what was acted on.
pub fn named(songs: &[SunoClip]) -> String {
    match songs {
        [one] => one.display_title(),
        _ => plural(songs.len() as i64, "{0} song", "{0} songs"),
    }
}

fn clips(request: &Value) -> Vec<SunoClip> {
    request["clips"].as_array().into_iter().flatten().filter_map(SunoClip::from_value).collect()
}

fn marked(request: &Value) -> Result<Vec<SunoClip>, Error> {
    let songs = clips(request);
    if songs.is_empty() {
        return Err(Error::api(t("Mark at least one song first.")));
    }
    Ok(songs)
}

pub fn asked(op: &str, request: &Value, state: &mut State) -> Result<Value, Error> {
    match op {
        "download_many" if request["marked"] == true => saving::download_many(marked(request)?, true, state),
        "download_many" => saving::download_many(clips(request), false, state),
        "download_many_go" => Ok(saving::download_many_go(state)),
        "export" => export(&clips(request), request["json"] == true, state),
        "trash_marked" => trash(marked(request)?, state),
        "trash_go" => {
            // The songs asked about, kept here rather than carried back and forth.
            let songs = std::mem::take(&mut state.several);
            let ids = songs.iter().map(|song| song.id.clone()).collect();
            for song in songs {
                state.changing.entry(song.id.clone()).or_insert((song, true));
            }
            state.then.push(Command::Trash { clip_ids: ids, trashed: true });
            Ok(json!({}))
        }
        "playlist_marked" => {
            let songs = marked(request)?;
            state.playlists_for = PlaylistsFor::Picking(songs.iter().map(|song| song.id.clone()).collect(), named(&songs));
            state.then.push(Command::Playlists);
            Ok(json!({}))
        }
        _ => {
            let songs = marked(request).map_err(|_| Error::api(t("Mark at least one song to batch edit.")))?;
            let form = batch_form(&songs);
            // Kept here: a form carrying hundreds of songs would be too big for Android to open.
            state.several = songs;
            form
        }
    }
}

/// Export catalog to CSV or JSON: the marked songs, or the list's when none are marked, written with the
/// desktop's own code. The app then asks where to keep it, as the desktop's save dialog does, and says
/// "Exported 3 songs to …" with the name chosen in place of `{name}`.
fn export(songs: &[SunoClip], json: bool, state: &State) -> Result<Value, Error> {
    if songs.is_empty() {
        return Err(Error::api(t("No songs to export.")));
    }
    let dir = state.download_dir.join("catalog");
    std::fs::create_dir_all(&dir).map_err(|e| Error::Io(e.to_string()))?;
    let (name, mime) = if json { ("Tin Pan.json", "application/json") } else { ("Tin Pan.csv", "text/csv") };
    let path = dir.join(name);
    if json { tinpan_core::export::export_json(songs, &path) } else { tinpan_core::export::export_csv(songs, &path) }?;
    let said = tf("Exported {0} to {1}.", &[&plural(songs.len() as i64, "{0} song", "{0} songs"), &"{name}"]);
    Ok(json!({ "event": "save_file", "path": path, "name": name, "mime": mime, "said": said }))
}

/// Into the trash after a yes; songs that are all in the trash already come out of it instead, as on the
/// desktop.
fn trash(songs: Vec<SunoClip>, state: &mut State) -> Result<Value, Error> {
    if songs.iter().all(|song| song.is_trashed == Some(true)) {
        let ids = songs.iter().map(|song| song.id.clone()).collect();
        for song in songs {
            state.changing.entry(song.id.clone()).or_insert((song, true));
        }
        state.then.push(Command::Trash { clip_ids: ids, trashed: false });
        return Ok(json!({}));
    }
    let songs: Vec<SunoClip> = songs.into_iter().filter(|song| song.is_trashed != Some(true)).collect();
    let question = match songs.as_slice() {
        [one] => tf("Move \"{0}\" to your Suno trash?", &[&one.display_title()]),
        _ => tf("Move {0} to your Suno trash?", &[&named(&songs)]),
    };
    state.several = songs;
    Ok(json!({ "event": "confirm", "text": question, "ok": t("Move to trash"), "request": { "op": "trash_go" } }))
}

fn batch_form(songs: &[SunoClip]) -> Result<Value, Error> {
    // The songs stay in `state.several` until Save.
    let fields = json!([
        { "id": "prefix", "label": plain(t("_Title prefix (optional)")), "kind": "text", "value": "" },
        { "id": "style", "label": plain(t("_Append to styles (optional)")), "kind": "text", "value": "" },
        { "id": "visibility", "label": plain(t("_Visibility")), "kind": "choice", "choices": [t("Keep as is"), t("Make public"), t("Make private")], "value": 0 },
        { "kind": "button", "label": t("Save"), "request": { "op": "batch_edit" } },
    ]);
    let intro = tf("Changes apply to {0}.", &[&plural(songs.len() as i64, "{0} song", "{0} songs")]);
    Ok(json!({ "event": "form", "title": t("Batch edit marked songs"), "intro": intro, "fields": fields }))
}

/// The batch edit as the desktop makes it: the prefix before each title (alone for a song with none), the
/// style words after each song's own, and the visibility for all.
pub fn batch_edit(request: &Value, state: &mut State) -> Result<Value, Error> {
    let values = &request["values"];
    let text = |id: &str| values[id].as_str().unwrap_or("").to_string();
    let (prefix, append) = (text("prefix").chars().take(LONGEST_PREFIX).collect::<String>(), text("style").chars().take(LONGEST_STYLE).collect::<String>());
    let public = match values["visibility"].as_u64() {
        Some(1) => Some(true),
        Some(2) => Some(false),
        _ => None,
    };
    if prefix.is_empty() && append.trim().is_empty() && public.is_none() {
        return Ok(json!({}));
    }
    let updates: Vec<MetadataUpdate> = std::mem::take(&mut state.several)
        .iter()
        .map(|song| {
            let title = song.title.as_deref().map(str::trim).unwrap_or("");
            let new_title = (!prefix.is_empty()).then(|| if title.is_empty() { prefix.trim().to_string() } else { format!("{prefix}{title}") });
            let existing = song.metadata.as_ref().and_then(|m| m.tags.as_deref()).unwrap_or("");
            let new_tags = (!append.trim().is_empty()).then(|| if existing.is_empty() { append.trim().to_string() } else { format!("{existing}, {}", append.trim()) });
            (song.id.clone(), new_title, new_tags, public)
        })
        .collect();
    state.then.push(Command::BatchEditMetadata { updates });
    Ok(json!({}))
}

/// The desktop form's limits on the two boxes.
const LONGEST_PREFIX: usize = 50;
const LONGEST_STYLE: usize = 100;

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn song(id: &str, title: &str, tags: &str) -> SunoClip {
        SunoClip::from_value(&json!({ "id": id, "title": title, "status": "complete", "metadata": { "tags": tags } })).unwrap()
    }

    fn state() -> State {
        State::new(PathBuf::new(), PathBuf::new())
    }

    #[test]
    fn nothing_marked_is_said_and_one_song_is_named() {
        assert!(asked("trash_marked", &json!({ "clips": [] }), &mut state()).is_err());
        assert_eq!(named(&[song("a", "Rain", "")]), "Rain");
        assert!(named(&[song("a", "Rain", ""), song("b", "Snow", "")]).contains('2'));
    }

    #[test]
    fn marked_songs_go_to_the_trash_after_a_yes() {
        let mut state = state();
        let asked = asked("trash_marked", &json!({ "clips": [song("a", "Rain", ""), song("b", "Snow", "")] }), &mut state).unwrap();
        assert_eq!(asked["event"], "confirm");
        assert!(state.then.is_empty(), "nothing until the yes");
        super::asked("trash_go", &asked["request"], &mut state).unwrap();
        assert!(matches!(&state.then[..], [Command::Trash { clip_ids, trashed: true }] if clip_ids.len() == 2));
        assert!(state.changing.contains_key("a") && state.changing.contains_key("b"), "named when they've gone");
    }

    #[test]
    fn a_batch_edit_changes_each_song_as_the_desktop_does() {
        let mut state = state();
        let form = asked("batch_edit_form", &json!({ "clips": [song("a", "Rain", "folk"), song("b", "", "")] }), &mut state).unwrap();
        let mut request = form["fields"][3]["request"].clone();
        request["values"] = json!({ "prefix": "Demo: ", "style": " warm", "visibility": 2 });
        batch_edit(&request, &mut state).unwrap();
        let Some(Command::BatchEditMetadata { updates }) = state.then.pop() else { panic!("nothing was sent") };
        assert_eq!(updates[0], ("a".to_string(), Some("Demo: Rain".to_string()), Some("folk, warm".to_string()), Some(false)));
        assert_eq!(updates[1], ("b".to_string(), Some("Demo:".to_string()), Some("warm".to_string()), Some(false)));
        assert!(request.get("clips").is_none(), "the songs stay here, not in the form");
        request["values"] = json!({ "prefix": "", "style": "", "visibility": 0 });
        batch_edit(&request, &mut state).unwrap();
        assert!(state.then.is_empty(), "nothing to change");
    }
}

//! The user's playlists: the list of them, picking one for a song, and a playlist's songs in order.

use serde_json::{Value, json};
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{t, tf};
use tinpan_core::playlist::Playlist;
use tinpan_net::{Command, Network};

use crate::{PlaylistsFor, State, plain, say, song};

/// The playlists just read, as what they were asked for: a list to pick from for a song, or the playlists
/// themselves, each with what can be done with it. Ones nobody here asked for are kept and not shown.
pub fn read(state: &mut State) -> Option<Value> {
    let list = |state: &State| json!({ "event": "list", "title": t("Playlists"), "rows": state.playlists.iter().map(row).collect::<Vec<_>>() });
    Some(match std::mem::replace(&mut state.playlists_for, PlaylistsFor::Nothing) {
        PlaylistsFor::Nothing => return None,
        PlaylistsFor::Picking(clip_ids, title) => picker(&state.playlists, &clip_ids, &title),
        PlaylistsFor::Showing if state.playlists.is_empty() => say(t("No playlists.")),
        PlaylistsFor::Showing => list(state),
        // Read again after a change: it takes the place of the playlists if they're showing, and the change is said.
        PlaylistsFor::Refresh(said) => {
            let mut list = list(state);
            list["refresh"] = json!(true);
            list["said"] = json!(said);
            list
        }
    })
}

fn row(playlist: &Playlist) -> Value {
    let name = playlist.display_name();
    json!({
        "id": "",
        "text": playlist.spoken_text(),
        "open": { "op": "playlist", "id": playlist.id },
        "actions": [
            {
                "label": plain(t("Rena_me playlist...")),
                "request": { "op": "rename_playlist", "id": playlist.id },
                "ask": { "field": "name", "title": tf("Rename {0}", &[&name]), "ok": t("Save"), "value": playlist.name },
            },
            {
                "label": plain(t("Cover _picture...")),
                "request": { "op": "playlist_cover", "id": playlist.id, "name": name },
                "pick": { "field": "path", "mime": "image/*", "types": ["image/jpeg", "image/png", "image/webp"] },
            },
            { "label": plain(t("Make an _album from it...")), "request": { "op": "album_form", "id": playlist.id } },
            {
                "label": plain(t("Dele_te playlist...")),
                "request": { "op": "trash_playlist", "id": playlist.id },
                "confirm": { "text": tf("Move the playlist \"{0}\" to the trash? The songs in it stay in your library.", &[&name]), "ok": t("Delete playlist") },
            },
        ],
    })
}

/// The kinds of album Suno makes, as it names them and as the desktop shows them.
const ALBUM_KINDS: [(&str, &str); 2] = [("lp", "Album"), ("ep", "EP")];

/// Make an album from it: the desktop's form, starting from the playlist's name and description.
pub fn album_form(playlist: &Playlist) -> Value {
    let fields = json!([
        { "id": "name", "label": plain(t("_Name")), "kind": "text", "value": playlist.name },
        { "id": "description", "label": plain(t("_Description")), "kind": "lines", "value": playlist.description },
        { "id": "kind", "label": plain(t("_Kind")), "kind": "choice", "choices": ALBUM_KINDS.iter().map(|(_, l)| t(l)).collect::<Vec<_>>(), "value": 0 },
        { "id": "publish", "label": plain(t("_Publish it now (otherwise it stays a draft on Suno)")), "kind": "check", "value": false },
        { "kind": "button", "label": t("Make album"), "request": { "op": "make_album", "id": playlist.id } },
    ]);
    let intro = t("Makes an album on Suno with this playlist's songs. Your plan has to allow albums.");
    json!({ "event": "form", "title": tf("Make an album from {0}", &[&playlist.display_name()]), "intro": intro, "fields": fields })
}

/// The album form came back; an empty name sends nothing, as on the desktop.
pub fn make_album(request: &Value) -> Option<Command> {
    let values = &request["values"];
    let name: String = values["name"].as_str().unwrap_or("").trim().chars().take(80).collect();
    if name.is_empty() {
        return None;
    }
    let kind = ALBUM_KINDS.get(values["kind"].as_u64().unwrap_or(0) as usize).map_or("lp", |(k, _)| k).to_string();
    let description = values["description"].as_str().unwrap_or("").trim().to_string();
    Some(Command::MakeAlbum { playlist_id: request["id"].as_str().unwrap_or("").to_string(), name, description, kind, publish: values["publish"] == true })
}

/// The playlists in the trash: picking one restores it, as on the desktop.
pub fn trashed(playlists: &[Playlist]) -> Value {
    if playlists.is_empty() {
        return say(t("No playlists in the trash."));
    }
    let rows: Vec<Value> = playlists.iter().map(|p| json!({ "id": "", "text": p.spoken_text(), "open": { "op": "restore_playlist", "id": p.id, "name": p.display_name() }, "once": true })).collect();
    json!({ "event": "list", "title": tf("Playlists in the trash ({0}). Enter restores one.", &[&playlists.len()]), "rows": rows })
}

/// Where a song, or the marked songs, go: a new playlist, named first, or one of the user's. Picking one
/// closes the list.
fn picker(playlists: &[Playlist], clip_ids: &[String], title: &str) -> Value {
    let mut rows = vec![json!({
        "id": "",
        "text": t("New playlist"),
        "open": { "op": "add_to", "clip_ids": clip_ids },
        "ask": { "field": "name", "title": plain(t("Name for a _new playlist")), "ok": t("Add") },
        "once": true,
    })];
    rows.extend(playlists.iter().map(|p| json!({ "id": "", "text": p.spoken_text(), "open": { "op": "add_to", "playlist": p.id, "clip_ids": clip_ids }, "once": true })));
    json!({ "event": "list", "title": tf("Add {0} to a playlist", &[&title]), "rows": rows })
}

/// A change to the playlists went through: they're read again, and `said` goes with them.
pub fn changed(state: &mut State, said: String) -> Option<Value> {
    state.playlists_for = PlaylistsFor::Refresh(said);
    state.then.push(Command::Playlists);
    None
}

/// The playlist last opened, as a list: its songs can also be moved and taken out.
pub fn songs(state: &State) -> Option<Value> {
    let (id, songs) = state.playlist_songs.as_ref()?;
    let name = state.playlists.iter().find(|p| &p.id == id).map_or_else(|| t("Playlists"), Playlist::display_name);
    let rows: Vec<Value> = songs.iter().map(|clip| song_in(clip, id)).collect();
    Some(json!({ "event": "list", "title": name, "rows": rows, "end": t("End of playlist.") }))
}

fn song_in(clip: &SunoClip, playlist_id: &str) -> Value {
    let mut row = song(clip, false);
    let action = |label: &str, request: Value| json!({ "label": plain(t(label)), "request": request });
    if let Some(actions) = row["actions"].as_array_mut() {
        actions.push(action("Remove from playlist", json!({ "op": "remove_from", "playlist": playlist_id })));
        actions.push(action("Move _up", json!({ "op": "move_in", "playlist": playlist_id, "by": -1 })));
        actions.push(action("Move do_wn", json!({ "op": "move_in", "playlist": playlist_id, "by": 1 })));
    }
    row
}

/// Moves a song one place up or down. It moves here at once, so moving again goes on from its new
/// place; Suno is told, and the playlist comes back as Suno has it if it refuses.
pub fn move_song(state: &mut State, network: &Network, playlist_id: &str, clip_id: &str, by: i64) -> Value {
    let Some((_, songs)) = state.playlist_songs.as_mut().filter(|(id, _)| id == playlist_id) else { return json!({}) };
    let Some(from) = songs.iter().position(|s| s.id == clip_id) else { return json!({}) };
    let to = from as i64 + by;
    if to < 0 || to >= songs.len() as i64 {
        return say(if by < 0 { t("Already first.") } else { t("Already last.") });
    }
    let to = to as usize;
    let moving = songs.remove(from);
    songs.insert(to, moving);
    let said = tf("{0} of {1}.", &[&(to + 1), &songs.len()]);
    network.send(Command::MovePlaylistSong { playlist_id: playlist_id.into(), clip_id: clip_id.into(), from, to });
    refreshed(state, said, Some(clip_id)).unwrap_or_else(|| json!({}))
}

/// Suno took songs out of a playlist: out of the list they go, and it's said which.
pub fn removed(state: &mut State, playlist_id: &str, clip_ids: &[String]) -> Option<Value> {
    let (_, songs) = state.playlist_songs.as_mut().filter(|(id, _)| id == playlist_id)?;
    let gone: Vec<String> = songs.iter().filter(|s| clip_ids.contains(&s.id)).map(SunoClip::display_title).collect();
    songs.retain(|s| !clip_ids.contains(&s.id));
    let name = state.playlists.iter().find(|p| p.id == playlist_id).map_or_else(|| t("Playlists"), Playlist::display_name);
    refreshed(state, tf("Removed {0} from {1}.", &[&gone.join(", "), &name]), None)
}

/// The playlist's songs again, in place of the list showing, with what to say and the row to stay on.
fn refreshed(state: &State, said: String, select: Option<&str>) -> Option<Value> {
    let mut list = songs(state)?;
    list["refresh"] = json!(true);
    list["said"] = json!(said);
    list["select"] = json!(select);
    Some(list)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn clip(id: &str) -> SunoClip {
        SunoClip::from_value(&json!({ "id": id, "title": id, "status": "complete" })).unwrap()
    }

    fn state() -> State {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        state.playlists = vec![Playlist::read(&json!({ "id": "p1", "name": "Road" }))];
        state.playlist_songs = Some(("p1".into(), vec![clip("a"), clip("b"), clip("c")]));
        state.playlists_for = PlaylistsFor::Showing;
        state
    }

    fn ids(list: &Value) -> Vec<&str> {
        list["rows"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap()).collect()
    }

    #[test]
    fn the_playlists_offer_renaming_and_deleting_and_deleting_asks_first() {
        let mut state = state();
        let list = read(&mut state).unwrap();
        assert!(read(&mut state).is_none(), "playlists nobody asked for aren't shown");
        assert_eq!((&list["event"], &list["rows"][0]["open"]), (&json!("list"), &json!({ "op": "playlist", "id": "p1" })));
        let actions = list["rows"][0]["actions"].as_array().unwrap();
        assert_eq!(actions[0]["ask"]["value"], "Road", "renaming starts from the name it has");
        assert_eq!(actions[1]["pick"]["mime"], "image/*", "a cover picture is chosen on the phone");
        assert_eq!(actions[2]["request"]["op"], "album_form");
        assert!(actions[3]["confirm"]["text"].as_str().unwrap().contains("Road"));
        assert!(list.get("refresh").is_none());
    }

    #[test]
    fn an_album_is_made_from_the_form_and_needs_a_name() {
        let form = album_form(&state().playlists[0]);
        let mut request = form["fields"][4]["request"].clone();
        request["values"] = json!({ "name": " ", "kind": 1 });
        assert!(make_album(&request).is_none());
        request["values"] = json!({ "name": "Road", "kind": 1, "publish": true });
        let Some(Command::MakeAlbum { playlist_id, kind, publish: true, .. }) = make_album(&request) else { panic!("not made") };
        assert_eq!((playlist_id.as_str(), kind.as_str()), ("p1", "ep"));
    }

    #[test]
    fn a_song_waiting_for_a_playlist_gets_a_list_to_pick_from() {
        let mut state = state();
        state.playlists_for = PlaylistsFor::Picking(vec!["abc".into()], "Rain".into());
        let list = read(&mut state).unwrap();
        assert!(list["title"].as_str().unwrap().contains("Rain"));
        assert_eq!(list["rows"][0]["ask"]["field"], "name", "a new playlist is named first");
        assert_eq!(list["rows"][1]["open"], json!({ "op": "add_to", "playlist": "p1", "clip_ids": ["abc"] }));
        assert!(list["rows"].as_array().unwrap().iter().all(|row| row["once"] == true));
    }

    #[test]
    fn a_change_reads_the_playlists_again_and_is_said_with_them() {
        let mut state = state();
        assert!(changed(&mut state, "Saved.".into()).is_none());
        assert!(matches!(state.then[..], [Command::Playlists]));
        let list = read(&mut state).unwrap();
        assert_eq!((&list["refresh"], &list["said"]), (&json!(true), &json!("Saved.")));
    }

    #[test]
    fn a_playlists_songs_can_be_moved_and_taken_out() {
        let list = songs(&state()).unwrap();
        let ops: Vec<&str> = list["rows"][0]["actions"].as_array().unwrap().iter().map(|a| a["request"]["op"].as_str().unwrap()).collect();
        assert!(ops.ends_with(&["remove_from", "move_in", "move_in"]));
        assert_eq!(list["rows"][0]["actions"].as_array().unwrap().last().unwrap()["request"], json!({ "op": "move_in", "playlist": "p1", "by": 1 }));
    }

    #[test]
    fn a_removed_song_leaves_the_playlist_and_is_named() {
        let mut state = state();
        let list = removed(&mut state, "p1", &["b".to_string()]).unwrap();
        assert_eq!(ids(&list), ["a", "c"]);
        assert_eq!(list["refresh"], true);
        let said = list["said"].as_str().unwrap();
        assert!(said.contains('b') && said.contains("Road"));
        assert!(removed(&mut state, "another", &["a".to_string()]).is_none());
    }
}

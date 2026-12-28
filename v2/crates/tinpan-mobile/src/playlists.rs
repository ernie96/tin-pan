//! The user's playlists: the list of them, picking one for a song, and a playlist's songs in order.

use serde_json::{Value, json};
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{t, tf};
use tinpan_core::playlist::Playlist;
use tinpan_net::{Command, Network};

use crate::rows::LIST_ONLY;
use crate::{State, plain, say, song};

/// The playlists just read, when they were asked for: a list to pick from for a song, or the playlists
/// themselves, each with what can be done with it. Read again after a change, they only take the place of
/// themselves if they're showing.
pub fn read(asked: bool, state: &mut State) -> Value {
    if asked && let Some((clip_ids, title)) = state.picking_for.take() {
        return picker(&state.playlists, &clip_ids, &title);
    }
    if asked && state.playlists.is_empty() {
        return say(t("No playlists."));
    }
    json!({ "event": "list", "title": t("Playlists"), "rows": state.playlists.iter().map(row).collect::<Vec<_>>(), "refresh": !asked })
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

/// A change to the playlists went through: it's said, and they're read again.
pub fn changed(state: &mut State, said: String) -> Value {
    state.then.push(Command::Playlists { asked: false });
    say(said)
}

fn name_of(state: &State, playlist_id: &str) -> String {
    state.playlists.iter().find(|p| p.id == playlist_id).map_or_else(|| t("Playlists"), Playlist::display_name)
}

/// A playlist's songs, as Suno has them: opened when it was asked for, else (after Suno refused a move) put in
/// place of the list showing.
pub fn opened(state: &mut State, playlist_id: String, songs: Vec<SunoClip>, asked: bool) -> Value {
    let empty = songs.is_empty();
    state.playlist_songs.insert(playlist_id.clone(), songs);
    if asked && empty {
        return say(tf("{0} is empty.", &[&name_of(state, &playlist_id)]));
    }
    let mut list = songs_list(state, &playlist_id);
    list["refresh"] = json!(!asked);
    list
}

/// An opened playlist as a list: its songs can also be moved and taken out.
fn songs_list(state: &State, playlist_id: &str) -> Value {
    let rows: Vec<Value> = state.playlist_songs.get(playlist_id).into_iter().flatten().map(|clip| song_in(clip, playlist_id, state.owns(clip))).collect();
    json!({ "event": "list", "title": name_of(state, playlist_id), "rows": rows, "end": t("End of playlist.") })
}

fn song_in(clip: &SunoClip, playlist_id: &str, mine: bool) -> Value {
    let mut row = song(clip, mine);
    let action = |label: &str, request: Value| json!({ "label": plain(t(label)), "request": request, LIST_ONLY: true });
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
    let Some(songs) = state.playlist_songs.get_mut(playlist_id) else { return json!({}) };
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
    refreshed(state, playlist_id, said, Some(clip_id))
}

/// Suno took songs out of a playlist: out of the list they go, and it's said which.
pub fn removed(state: &mut State, playlist_id: &str, clip_ids: &[String]) -> Option<Value> {
    let songs = state.playlist_songs.get_mut(playlist_id)?;
    let gone: Vec<String> = songs.iter().filter(|s| clip_ids.contains(&s.id)).map(SunoClip::display_title).collect();
    songs.retain(|s| !clip_ids.contains(&s.id));
    let said = tf("Removed {0} from {1}.", &[&gone.join(", "), &name_of(state, playlist_id)]);
    Some(refreshed(state, playlist_id, said, None))
}

/// The playlist's songs again, in place of the list showing, with what to say and the row to stay on.
fn refreshed(state: &State, playlist_id: &str, said: String, select: Option<&str>) -> Value {
    let mut list = songs_list(state, playlist_id);
    list["refresh"] = json!(true);
    list["said"] = json!(said);
    list["select"] = json!(select);
    list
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
        state.playlist_songs.insert("p1".into(), vec![clip("a"), clip("b"), clip("c")]);
        state
    }

    fn ids(list: &Value) -> Vec<&str> {
        list["rows"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap()).collect()
    }

    #[test]
    fn the_playlists_offer_renaming_and_deleting_and_deleting_asks_first() {
        let mut state = state();
        let list = read(true, &mut state);
        assert_eq!((&list["event"], &list["rows"][0]["open"]), (&json!("list"), &json!({ "op": "playlist", "id": "p1" })));
        let actions = list["rows"][0]["actions"].as_array().unwrap();
        assert_eq!(actions[0]["ask"]["value"], "Road", "renaming starts from the name it has");
        assert_eq!(actions[1]["pick"]["mime"], "image/*", "a cover picture is chosen on the phone");
        assert_eq!(actions[2]["request"]["op"], "album_form");
        assert!(actions[3]["confirm"]["text"].as_str().unwrap().contains("Road"));
        assert_eq!(list["refresh"], false);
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
        state.picking_for = Some((vec!["abc".into()], "Rain".into()));
        assert_eq!(read(false, &mut state)["refresh"], true, "a list read again after a change isn't what the song waits for");
        let list = read(true, &mut state);
        assert!(list["title"].as_str().unwrap().contains("Rain"));
        assert_eq!(list["rows"][0]["ask"]["field"], "name", "a new playlist is named first");
        assert_eq!(list["rows"][1]["open"], json!({ "op": "add_to", "playlist": "p1", "clip_ids": ["abc"] }));
        assert!(list["rows"].as_array().unwrap().iter().all(|row| row["once"] == true));
    }

    #[test]
    fn a_change_is_said_and_the_playlists_are_read_again() {
        let mut state = state();
        assert_eq!(changed(&mut state, "Saved.".into())["said"], "Saved.");
        assert!(matches!(state.then[..], [Command::Playlists { asked: false }]));
        let list = read(false, &mut state);
        assert_eq!((&list["refresh"], &list["said"]), (&json!(true), &json!(null)), "the list only takes its own place");
    }

    #[test]
    fn a_playlists_songs_can_be_moved_and_taken_out() {
        let list = songs_list(&state(), "p1");
        let ops: Vec<&str> = list["rows"][0]["actions"].as_array().unwrap().iter().map(|a| a["request"]["op"].as_str().unwrap()).collect();
        assert!(ops.ends_with(&["remove_from", "move_in", "move_in"]));
        assert_eq!(list["rows"][0]["actions"].as_array().unwrap().last().unwrap()["request"], json!({ "op": "move_in", "playlist": "p1", "by": 1 }));
    }

    #[test]
    fn a_removed_song_leaves_the_playlist_and_is_named() {
        let mut state = state();
        // Another playlist opened from this one leaves this one working, for going back to it.
        opened(&mut state, "p2".into(), vec![clip("z")], true);
        let list = removed(&mut state, "p1", &["b".to_string()]).unwrap();
        assert_eq!(ids(&list), ["a", "c"]);
        assert_eq!(list["refresh"], true);
        let said = list["said"].as_str().unwrap();
        assert!(said.contains('b') && said.contains("Road"));
        assert!(removed(&mut state, "another", &["a".to_string()]).is_none());
    }
}

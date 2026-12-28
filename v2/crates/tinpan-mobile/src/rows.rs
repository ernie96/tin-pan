//! A song's row after something about the song changed. The app keeps the rows, some of them in lists only it has
//! (Up next), so what comes to it is an event with only the changed fields, and it asks here for each of its rows of
//! that song to be drawn again with them. A row is drawn from the song as its own list has it, never from an older
//! copy kept here, and keeps what only that list gives it.

use serde_json::{Value, json};
use tinpan_core::clip::SunoClip;

use crate::{State, song};

/// Set on an action that only the list a row is in gives it (Remove from playlist, Remove from Up next).
pub const LIST_ONLY: &str = "list_only";
/// Set on a row that says something of its list's own instead of the song's line (a contest).
pub const OWN_TEXT: &str = "own_text";

/// A song changed: `change` has the fields that did, named as in the song itself. The copies kept here for lists
/// drawn again later change with it.
pub fn changed(state: &mut State, clip_id: &str, change: Value, said: String) -> Value {
    let found = state.found.values_mut().flat_map(|found| found.songs.iter_mut());
    let shelves = state.shelves.iter_mut().flat_map(|shelf| shelf.songs.iter_mut());
    for kept in state.playlist_songs.values_mut().flatten().chain(found).chain(shelves).filter(|song| song.id == clip_id) {
        if let Some(new) = with_change(&json!(kept), &change) {
            *kept = new;
        }
    }
    json!({ "event": "row", "id": clip_id, "change": change, "said": said })
}

/// The app's row (as `song` drew it) with the change made; None when it holds no song.
pub fn redrawn(row: &Value, change: &Value) -> Option<Value> {
    let mut new = song(&with_change(&row["clip"], change)?, row["mine"] == true);
    if row[OWN_TEXT] == true {
        new["text"] = row["text"].clone();
        new[OWN_TEXT] = json!(true);
    }
    // The list's own actions, where they were: before the song's, or after them.
    let old: &[Value] = row["actions"].as_array().map_or(&[], Vec::as_slice);
    let first = old.iter().take_while(|action| action[LIST_ONLY] == true).count();
    let last = old[first..].iter().filter(|action| action[LIST_ONLY] == true);
    if let Some(actions) = new["actions"].as_array_mut() {
        actions.extend(last.cloned());
        actions.splice(0..0, old[..first].iter().cloned());
    }
    Some(new)
}

fn with_change(clip: &Value, change: &Value) -> Option<SunoClip> {
    let mut clip = clip.clone();
    merge(&mut clip, change);
    SunoClip::from_value(&clip)
}

/// Puts `change`'s fields in `into`, going into objects (a song's metadata) rather than replacing them.
fn merge(into: &mut Value, change: &Value) {
    let Value::Object(fields) = change else {
        *into = change.clone();
        return;
    };
    if !into.is_object() {
        *into = json!({});
    }
    for (name, value) in fields {
        merge(&mut into[name.as_str()], value);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn rain() -> SunoClip {
        SunoClip::from_value(&json!({ "id": "abc", "title": "Rain", "status": "complete", "handle": "ana", "metadata": { "tags": "folk", "prompt": "la" } })).unwrap()
    }

    fn ops(row: &Value) -> Vec<&str> {
        row["actions"].as_array().unwrap().iter().map(|a| a["request"]["op"].as_str().unwrap()).collect()
    }

    #[test]
    fn a_row_drawn_again_keeps_whose_it_is_and_the_actions_of_its_list() {
        let mut row = song(&rain(), false);
        let own = |op: &str| json!({ "label": op, "request": { "op": op }, LIST_ONLY: true });
        let actions = row["actions"].as_array_mut().unwrap();
        actions.insert(0, own("queue_remove"));
        actions.push(own("remove_from"));
        actions.push(own("move_in"));
        let new = redrawn(&row, &json!({ "is_liked": true, "metadata": { "can_remix": false } })).unwrap();
        assert_eq!(new["mine"], false);
        assert!(new["text"].as_str().unwrap().contains("liked"));
        assert_eq!((ops(&new).first(), &ops(&new)[ops(&new).len() - 2..]), (Some(&"queue_remove"), &["remove_from", "move_in"][..]));
        assert_eq!(ops(&new).len(), ops(&row).len());
        assert_eq!((&new["clip"]["metadata"]["tags"], &new["clip"]["metadata"]["can_remix"]), (&json!("folk"), &json!(false)), "the rest of the song stays");
        assert_eq!(redrawn(&new, &json!({ "is_liked": true })).unwrap(), new, "the same change twice does nothing more");
        assert!(redrawn(&json!({ "text": "Playlists" }), &json!({ "is_liked": true })).is_none());
    }

    #[test]
    fn a_row_with_a_text_of_its_own_keeps_it() {
        let mut row = song(&rain(), false);
        row["text"] = json!("A contest, ends soon");
        row[OWN_TEXT] = json!(true);
        let liked = json!({ "is_liked": true });
        let twice = redrawn(&redrawn(&row, &liked).unwrap(), &liked).unwrap();
        assert_eq!(twice["text"], "A contest, ends soon");
    }

    #[test]
    fn a_list_drawn_again_from_here_has_the_change_too() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        state.playlist_songs.insert("p1".into(), vec![rain()]);
        let event = changed(&mut state, "abc", json!({ "is_liked": true, "title": "Snow" }), "Liked.".into());
        assert_eq!((&event["event"], &event["id"], &event["said"]), (&json!("row"), &json!("abc"), &json!("Liked.")));
        let kept = &state.playlist_songs["p1"][0];
        assert!(kept.is_liked && kept.title.as_deref() == Some("Snow") && kept.lyrics() == Some("la"));
    }
}
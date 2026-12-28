//! Lists made from the user's own library: a search of it, and the songs in its trash. Each comes a page
//! at a time, with a row at its end that fetches the next page.

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::api::LibraryQuery;
use tinpan_core::clip::SunoClip;
use tinpan_core::config::LibraryConfig;
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::json::FeedPage;
use tinpan_net::{Command, Network};

use crate::{State, failure, plain, say, song};

pub const SEARCH: &str = "search";
pub const TRASH: &str = "trash";

/// One of these lists as far as it has been read.
pub struct Found {
    /// What was searched for; nothing for the trash.
    term: String,
    pub songs: Vec<SunoClip>,
    /// Where the next page starts, when there is one.
    next: Option<String>,
    /// The request whose answer is waited for, and whether it's for the next page.
    asked: Option<(u32, bool)>,
}

/// Asks for a list's first page, or (`more`) for its next one when that list is still the one read.
pub fn ask(kind: &'static str, term: &str, more: bool, state: &mut State, network: &Network) -> Value {
    let more = more && state.found.get(kind).is_some_and(|found| found.term == term && found.next.is_some());
    if !more {
        state.found.insert(kind, Found { term: term.into(), songs: Vec::new(), next: None, asked: None });
    }
    state.lists_asked += 1;
    let serial = state.lists_asked;
    let Some(found) = state.found.get_mut(kind) else { return json!({}) };
    // The next page is on its way already.
    if more && found.asked.is_some() {
        return json!({});
    }
    found.asked = Some((serial, more));
    // A search follows the Library filters, as on the desktop; the trash shows all of it.
    let library = if kind == TRASH {
        let mut trash = LibraryConfig::default();
        trash.show.insert("trashed".into(), "True".into());
        trash
    } else {
        state.library.clone()
    };
    let query = LibraryQuery { cursor: found.next.clone().filter(|_| more), search: (kind == SEARCH).then(|| term.to_string()), library };
    network.send(Command::ListPage { query, tag: format!("{kind} {serial}") });
    if kind == SEARCH && !more { say(t("Searching.")) } else { json!({}) }
}

/// A page came: the list opens, or grows in place with the first new song chosen. A page of a list that
/// has been asked for again since is dropped.
pub fn answered(page: Result<FeedPage, Error>, tag: &str, state: &mut State) -> Option<Value> {
    let (kind, serial) = tag.split_once(' ')?;
    let found = state.found.get_mut(kind)?;
    let (asked, more) = found.asked?;
    if serial.parse() != Ok(asked) {
        return None;
    }
    found.asked = None;
    let page = match page {
        Ok(page) => page,
        Err(error) => return Some(failure("failed", &error, json!({}))),
    };
    let mut new: Vec<SunoClip> = page.clips.into_iter().filter(|clip| found.songs.iter().all(|song| song.id != clip.id)).collect();
    if kind == TRASH {
        // So each offers Restore and Delete forever, whatever Suno says of it here.
        new.iter_mut().for_each(|clip| clip.is_trashed = Some(true));
    }
    found.next = page.next_cursor.filter(|_| page.has_more.unwrap_or(true));
    let first_new = new.first().map(|clip| clip.id.clone());
    let added = new.len();
    found.songs.extend(new);
    let count = found.songs.len() as i64;
    let said = match kind {
        _ if more => tf("{0} more.", &[&added]),
        SEARCH => tf("{0} matching {1}.", &[&plural(count, "{0} song", "{0} songs"), &found.term]),
        _ if count == 0 => t("No songs."),
        _ => plural(count, "{0} song.", "{0} songs."),
    };
    if found.songs.is_empty() {
        return Some(say(said));
    }
    let mut list = list(kind, found);
    list["said"] = json!(said);
    if more {
        list["refresh"] = json!(true);
        list["select"] = json!(first_new);
    }
    Some(list)
}

fn list(kind: &str, found: &Found) -> Value {
    let mut rows: Vec<Value> = found.songs.iter().map(|clip| song(clip, true)).collect();
    if found.next.is_some() {
        let next = if kind == SEARCH { json!({ "op": "library_search", "term": found.term, "more": true }) } else { json!({ "op": "trash_list", "more": true }) };
        rows.push(json!({ "id": "", "text": t("More songs"), "open": next }));
    }
    let title = if kind == SEARCH { format!("{}: {}", t("Search your songs"), found.term) } else { plain(t("Songs in the _trash")) };
    json!({ "event": "list", "title": title, "rows": rows })
}

/// Songs that left where they were (into the trash, out of it, or for good) leave these lists too, and the
/// playlists as opened, so one drawn again doesn't bring them back.
pub fn gone(state: &mut State, clip_ids: &[String]) {
    let found = state.found.values_mut().map(|found| &mut found.songs);
    for songs in found.chain(state.playlist_songs.values_mut()) {
        songs.retain(|song| !clip_ids.contains(&song.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State::new(std::env::temp_dir(), std::env::temp_dir())
    }

    fn page(ids: &[&str], next: Option<&str>) -> Result<FeedPage, Error> {
        let clips = ids.iter().map(|id| SunoClip::from_value(&json!({ "id": id, "title": id, "status": "complete" })).unwrap()).collect();
        Ok(FeedPage { clips, next_cursor: next.map(str::to_string), has_more: Some(next.is_some()) })
    }

    #[test]
    fn a_search_opens_as_a_list_and_grows_a_page_at_a_time() {
        let (mut state, network) = (state(), Network::start());
        assert_eq!(ask(SEARCH, "rain", false, &mut state, &network)["event"], "say");
        let list = answered(page(&["a", "b"], Some("c2")), "search 1", &mut state).unwrap();
        assert_eq!(list["event"], "list");
        assert!(list["title"].as_str().unwrap().ends_with(": rain") && list["said"].as_str().unwrap().contains("rain"));
        let rows = list["rows"].as_array().unwrap();
        assert_eq!((rows.len(), &rows[2]["open"]), (3, &json!({ "op": "library_search", "term": "rain", "more": true })));
        assert!(list["refresh"].is_null());

        assert_eq!(ask(SEARCH, "rain", true, &mut state, &network), json!({}));
        assert_eq!(ask(SEARCH, "rain", true, &mut state, &network), json!({}), "asked for once");
        let more = answered(page(&["b", "c"], None), "search 2", &mut state).unwrap();
        assert_eq!((&more["refresh"], &more["select"]), (&json!(true), &json!("c")));
        assert!(more["title"].as_str().unwrap().ends_with(": rain"), "the same list, so it grows in place");
        assert_eq!(more["rows"].as_array().unwrap().len(), 3, "three songs, none twice, and no more to fetch");
    }

    #[test]
    fn an_answer_to_a_list_asked_for_again_is_dropped() {
        let (mut state, network) = (state(), Network::start());
        ask(SEARCH, "rain", false, &mut state, &network);
        ask(SEARCH, "snow", false, &mut state, &network);
        assert!(answered(page(&["a"], None), "search 1", &mut state).is_none());
        assert!(answered(page(&["a"], None), "search 2", &mut state).unwrap()["title"].as_str().unwrap().ends_with("snow"));
        // "More" on the older list, still open under the new one, starts that search again.
        assert_eq!(ask(SEARCH, "rain", true, &mut state, &network)["event"], "say");
    }

    #[test]
    fn songs_in_the_trash_offer_restoring_and_deleting_and_nothing_found_is_said() {
        let (mut state, network) = (state(), Network::start());
        assert_eq!(ask(TRASH, "", false, &mut state, &network), json!({}));
        let list = answered(page(&["a"], None), "trash 1", &mut state).unwrap();
        let ops: Vec<&str> = list["rows"][0]["actions"].as_array().unwrap().iter().map(|a| a["request"]["op"].as_str().unwrap()).collect();
        assert!(ops.contains(&"restore") && ops.contains(&"delete_forever") && !ops.contains(&"trash"));
        gone(&mut state, &["a".into()]);
        assert!(state.found[TRASH].songs.is_empty());

        ask(TRASH, "", false, &mut state, &network);
        assert_eq!(answered(page(&[], None), "trash 2", &mut state).unwrap()["event"], "say");
        ask(SEARCH, "x", false, &mut state, &network);
        assert_eq!(answered(Err(Error::api("No.")), "search 3", &mut state).unwrap()["event"], "failed");
    }
}

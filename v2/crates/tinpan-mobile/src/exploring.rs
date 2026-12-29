//! Discovering songs, as the desktop's Discover menu and the Song menu's Related songs and Comments:
//! Explore's shelves, Suno contests, Find a creator, Open a Suno link, a song's stems, its credits and remix
//! count, its creator's playlists, its tempo and key, and its comments. Each comes as a list or a page the app
//! shows; a song's own ones open from two of its actions, Related songs and Comments, as the desktop's
//! submenus do, so a song row keeps fewer actions than a screen reader's actions menu can hold.

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::clip::SunoClip;
use tinpan_core::discover::{Comment, Contest, CreatorPage, CreditedSong, ExploreShelf, creator_handle};
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::link::read_song_link;
use tinpan_net::{Command, PlaylistChange};

use crate::rows::{self, OWN_TEXT};
use crate::{State, from_song, list, page, plain, say, song};

/// The requests handled here that aren't about one song.
pub const OPS: [&str; 7] = ["explore", "shelf", "contests", "find_creator", "open_link", "credited_song", "other_playlist"];

/// The requests about one song handled here.
pub const SONG_OPS: [&str; 10] = ["related", "comments_list", "existing_stems", "family", "credits", "creator_playlists", "bpm", "comments", "post_comment", "show_remixes"];

pub fn asked(op: &str, request: &Value, state: &mut State) -> Result<Value, Error> {
    let text = |name: &str| request[name].as_str().unwrap_or("").trim().to_string();
    match op {
        "explore" => state.then.push(Command::Explore { announce: true }),
        "shelf" => return shelf(&text("title"), state),
        "contests" => state.then.push(Command::Contests { announce: true }),
        "find_creator" => {
            let handle = creator_handle(&text("handle"));
            if !handle.is_empty() {
                state.then.push(Command::Creator { handle });
            }
        }
        "open_link" => match read_song_link(&text("link")) {
            Some(link) => state.then.push(Command::OpenLink { link }),
            None => return Err(Error::api(t("That isn't a link to a Suno song."))),
        },
        "credited_song" => state.then.push(Command::CreditedSong { clip_id: text("id"), title: text("title") }),
        _ => {
            let change = match text("change").as_str() {
                "like" => PlaylistChange::Like(true),
                "unlike" => PlaylistChange::Like(false),
                "save" => PlaylistChange::Save(true),
                "unsave" => PlaylistChange::Save(false),
                _ => PlaylistChange::Songs,
            };
            state.then.push(Command::OtherPlaylist { id: text("id"), name: text("name"), change });
        }
    }
    Ok(json!({}))
}

/// A request about one song; the plain ones (similar, remixes, the original, the creator) are in lib.rs.
pub fn song_asked(op: &str, request: &Value, clip: SunoClip, mine: bool, state: &mut State) -> Result<Value, Error> {
    let handle = handle_of(&clip);
    match op {
        "related" => return Ok(related(&clip, mine)),
        "comments_list" => return Ok(comment_actions(&clip)),
        "existing_stems" => state.then.push(Command::ExistingStems { clip: Box::new(clip) }),
        "family" => {
            let said = tf("Looking up the family tree of {0}.", &[&clip.display_title()]);
            // The lists are on the app's side, so only the songs Suno lists show here, not your own private ones.
            state.then.push(Command::Family { clip: Box::new(clip), children: Vec::new() });
            return Ok(say(said));
        }
        "credits" => state.then.push(Command::Credits { clip: Box::new(clip) }),
        "creator_playlists" => match handle {
            Some(handle) => state.then.push(Command::CreatorPlaylists { handle }),
            None => return Err(Error::api(t("Suno didn't say who made this song."))),
        },
        "bpm" => {
            from_song::finished(&clip)?;
            let said = tf("Listening for the tempo and key of {0}.", &[&clip.display_title()]);
            state.then.push(Command::TempoAndKey { clip: Box::new(clip), file: None });
            return Ok(say(said));
        }
        "comments" => state.then.push(Command::Comments { clip: Box::new(clip) }),
        "post_comment" => {
            let words: String = request["text"].as_str().unwrap_or("").trim().chars().take(LONGEST_COMMENT).collect();
            if !words.is_empty() {
                state.then.push(Command::PostComment { clip_id: clip.id, text: words });
            }
        }
        // Sharing, Show or hide the list of remixes on the song's page.
        _ => {
            let show = clip.metadata.as_ref().and_then(|m| m.show_remix) != Some(true);
            state.then.push(Command::ShowRemixes { clip_id: clip.id.clone(), show });
        }
    }
    Ok(json!({}))
}

/// The song's creator, when Suno named one.
fn handle_of(clip: &SunoClip) -> Option<String> {
    clip.handle.as_deref().map(str::trim).filter(|handle| !handle.is_empty()).map(str::to_string)
}

/// The desktop form's limit on a comment.
const LONGEST_COMMENT: usize = 1000;

/// A list of what can be opened from a song, each with the song; picking one closes the list.
fn song_list(title: String, clip: &SunoClip, entries: Vec<(String, Value)>) -> Value {
    let rows: Vec<Value> = entries
        .into_iter()
        .map(|(text, mut open)| {
            let ask = open.as_object_mut().and_then(|o| o.remove("ask"));
            open["clip"] = json!(clip);
            let mut row = json!({ "id": "", "text": text, "open": open, "once": true });
            if let Some(ask) = ask {
                row["ask"] = ask;
            }
            row
        })
        .collect();
    json!({ "event": "list", "title": title, "rows": rows })
}

/// Related songs, as the desktop's submenu.
fn related(clip: &SunoClip, mine: bool) -> Value {
    let entry = |label: &str, op: &str| (plain(t(label)), json!({ "op": op }));
    let mut entries = vec![entry("Similar so_ngs", "similar")];
    if !mine && handle_of(clip).is_some() {
        entries.extend([entry("_Creator's songs", "creator"), entry("Creator's play_lists", "creator_playlists")]);
    }
    entries.extend([
        entry("_Original song", "original"),
        entry("Covers and _remixes of it", "remixes"),
        entry("Its _family tree", "family"),
        entry("Cre_dits and remix count", "credits"),
    ]);
    song_list(plain(t("Related so_ngs")), clip, entries)
}

/// Comments, as the desktop's submenu: read them, or write one.
fn comment_actions(clip: &SunoClip) -> Value {
    let write = json!({ "op": "post_comment", "ask": { "field": "text", "title": tf("Comment on {0}", &[&clip.display_title()]), "ok": t("Post") } });
    song_list(plain(t("_Comments")), clip, vec![(plain(t("S_how comments")), json!({ "op": "comments" })), (plain(t("_Write a comment...")), write)])
}

// ── What comes back ─────────────────────────────────────────────────

/// Explore's shelves, each a row that opens its songs.
pub fn explored(shelves: Vec<ExploreShelf>, state: &mut State) -> Value {
    if shelves.is_empty() {
        return say(t("No songs."));
    }
    let rows: Vec<Value> = shelves.iter().map(|shelf| json!({ "id": "", "text": tf("{0}, {1} songs", &[&shelf.title, &shelf.songs.len()]), "open": { "op": "shelf", "title": shelf.title } })).collect();
    state.shelves = shelves;
    json!({ "event": "list", "title": t("Explore"), "rows": rows })
}

fn shelf(title: &str, state: &mut State) -> Result<Value, Error> {
    match state.shelves.iter().find(|shelf| shelf.title == title) {
        Some(shelf) => Ok(list(shelf.title.clone(), &shelf.songs, state)),
        // Suno has changed its shelves since that list was read: Explore is read again.
        None => {
            state.then.push(Command::Explore { announce: true });
            Ok(json!({}))
        }
    }
}

/// Contests: each contest's song, said as the contest (its title, when it ends, its entries). One without
/// a song stays in the list, as on the desktop, with nothing to play.
pub fn contests(contests: &[Contest], songs: &[SunoClip], state: &State) -> Value {
    let mut rows: Vec<Value> = Vec::new();
    for contest in contests {
        match contest.base_clip_id.as_deref().and_then(|id| songs.iter().find(|song| song.id == id)) {
            Some(clip) if rows.iter().any(|row| row["id"] == clip.id.as_str()) => {}
            Some(clip) => {
                let mut row = song(clip, state.owns(clip));
                row["text"] = json!(contest.spoken_text());
                row[OWN_TEXT] = json!(true);
                rows.push(row);
            }
            // Opening it says so, as the desktop does, with the contest.
            None => rows.push(json!({
                "id": "",
                "text": contest.spoken_text(),
                "open": { "op": "page", "title": contest.title, "text": format!("{}\n\n{}", tf("{0} has no song to play.", &[&contest.title]), contest.spoken_text()) },
            })),
        }
    }
    if rows.is_empty() {
        return say(t("No songs."));
    }
    json!({ "event": "list", "title": t("Suno contests"), "rows": rows })
}

/// A creator's songs: About this creator first, then the songs.
pub fn creator_songs(title: String, songs: &[SunoClip], page: &CreatorPage, state: &State) -> Value {
    let mut shown = list(title, songs, state);
    let about = json!({ "id": "", "text": plain(t("About this cr_eator")), "open": { "op": "page", "title": page.name(), "text": page.info_lines().join("\n") } });
    if let Some(rows) = shown["rows"].as_array_mut() {
        rows.insert(0, about);
    }
    shown
}

/// A song's family tree, each line opening its song.
pub fn family(clip: &SunoClip, family: &tinpan_core::family::Family) -> Value {
    let rows: Vec<Value> = family
        .lines()
        .into_iter()
        .map(|(text, song)| match song {
            Some((id, title)) => json!({ "id": "", "text": text, "open": { "op": "credited_song", "id": id, "title": title } }),
            None => json!({ "id": "", "text": text }),
        })
        .collect();
    json!({ "event": "list", "title": tf("Family tree of {0}", &[&clip.display_title()]), "rows": rows })
}

/// Credits and remix count: the count, then the songs it credits; one picked opens as a list.
pub fn credits(clip: &SunoClip, sources: &[CreditedSong], count: Option<i64>, capped: bool) -> Value {
    let count = match count {
        Some(n) if capped => tf("Remixes and covers: {0} or more.", &[&n]),
        Some(n) => plural(n, "{0} remix or cover.", "{0} remixes and covers."),
        None => t("Suno didn't say how many remixes it has."),
    };
    let mut rows = vec![json!({ "id": "", "text": count })];
    if sources.is_empty() {
        rows.push(json!({ "id": "", "text": t("It credits no other songs.") }));
    }
    rows.extend(sources.iter().map(|source| match source.clip_id.as_deref().filter(|_| !source.deleted) {
        Some(id) => json!({ "id": "", "text": source.spoken_text(), "open": { "op": "credited_song", "id": id, "title": source.title } }),
        None => json!({ "id": "", "text": source.spoken_text() }),
    }));
    json!({ "event": "list", "title": tf("Credits for {0}", &[&clip.display_title()]), "rows": rows })
}

/// A creator's public playlists: each opens its songs, and can be liked or saved to the library.
pub fn creator_playlists(page: &CreatorPage) -> Value {
    if page.playlists.is_empty() {
        return say(tf("{0} has no public playlists.", &[&page.name()]));
    }
    let rows: Vec<Value> = page
        .playlists
        .iter()
        .map(|playlist| {
            let request = |change: &str| json!({ "op": "other_playlist", "id": playlist.id, "name": playlist.display_name(), "change": change });
            let action = |label: &str, change: &str| json!({ "label": t(label), "request": request(change) });
            json!({
                "id": "",
                "text": playlist.spoken_text(),
                "open": request("songs"),
                "actions": [
                    action("Like it", "like"),
                    action("Remove your like", "unlike"),
                    action("Save it to your library", "save"),
                    action("Remove it from your library", "unsave"),
                ],
            })
        })
        .collect();
    json!({ "event": "list", "title": tf("Playlists of {0}", &[&page.name()]), "rows": rows })
}

pub fn comments(clip: &SunoClip, comments: &[Comment]) -> Value {
    if comments.is_empty() {
        return say(t("No comments."));
    }
    let text = comments.iter().map(Comment::spoken_text).collect::<Vec<_>>().join("\n\n");
    page(tf("Comments on {0} ({1})", &[&clip.display_title(), &comments.len()]), text)
}

/// Shown or hidden on the song's page: the song's row says so from now on.
pub fn remixes_shown(clip_id: &str, show: bool, state: &mut State) -> Value {
    let said = if show { t("The song's page now lists its remixes.") } else { t("The song's page no longer lists its remixes.") };
    rows::changed(state, clip_id, json!({ "metadata": { "show_remix": show } }), said)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn rain(handle: Option<&str>) -> SunoClip {
        SunoClip::from_value(&json!({ "id": "abc", "title": "Rain", "status": "complete", "handle": handle })).unwrap()
    }

    #[test]
    fn related_songs_offer_the_creator_only_for_someone_elses_song() {
        let theirs = related(&rain(Some("ana")), false);
        let ops: Vec<&str> = theirs["rows"].as_array().unwrap().iter().map(|r| r["open"]["op"].as_str().unwrap()).collect();
        assert!(ops.contains(&"creator") && ops.contains(&"creator_playlists") && ops.contains(&"credits"));
        let mine = related(&rain(Some("me")), true);
        assert!(mine["rows"].as_array().unwrap().iter().all(|r| r["open"]["op"] != "creator" && r["open"]["clip"]["id"] == "abc"));
        let comments = comment_actions(&rain(None));
        assert_eq!(comments["rows"][1]["ask"]["field"], "text", "writing one asks for the words");
        assert!(comments["rows"][1]["open"].get("ask").is_none());
    }

    #[test]
    fn only_a_finished_song_is_listened_to_for_its_tempo_and_key() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let making = SunoClip { status: Some("streaming".into()), ..rain(None) };
        assert!(song_asked("bpm", &json!({}), making, true, &mut state).is_err());
        assert!(state.then.is_empty());
        song_asked("bpm", &json!({}), rain(None), true, &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::TempoAndKey { file: None, .. })));
    }

    #[test]
    fn a_link_that_isnt_a_suno_song_is_said() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        assert!(asked("open_link", &json!({ "link": "https://example.com" }), &mut state).is_err());
        asked("open_link", &json!({ "link": "https://suno.com/song/3f2a9b10-1111-2222-3333-444455556666" }), &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::OpenLink { .. })));
        asked("find_creator", &json!({ "handle": "https://suno.com/@ana" }), &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::Creator { handle }) if handle == "ana"));
    }

    #[test]
    fn a_contest_without_a_song_stays_in_the_list() {
        let contest = |title: &str, clip: Option<&str>| Contest { title: title.into(), description: String::new(), ends: None, entries: 0, base_clip_id: clip.map(str::to_string) };
        let list = contests(&[contest("Spring", Some("abc")), contest("Summer", None)], &[rain(None)], &State::new(PathBuf::new(), PathBuf::new()));
        let rows = list["rows"].as_array().unwrap();
        assert_eq!((rows[0]["id"].as_str(), rows[1]["id"].as_str()), (Some("abc"), Some("")));
        assert!(rows[0]["text"].as_str().unwrap().contains("Spring"), "said as the contest");
    }

    #[test]
    fn credits_open_the_songs_still_on_suno() {
        let source = |id: Option<&str>, deleted| CreditedSong { clip_id: id.map(str::to_string), title: "Old".into(), creator: None, relationship: None, deleted };
        let list = credits(&rain(None), &[source(Some("x"), false), source(Some("y"), true)], Some(3), false);
        let rows = list["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 3, "the count, then the two songs");
        assert_eq!(rows[1]["open"]["id"], "x");
        assert!(rows[2].get("open").is_none(), "a deleted song can't be opened");
    }
}

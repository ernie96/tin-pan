//! Your songs: the library, workspaces, reactions, details, the trash and timed words.

use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};

use super::{LibraryQuery, SITE, SunoApi, Workspace, cant_reach_suno, escape, wait_for};
use crate::clip::SunoClip;
use crate::config::LibraryConfig;
use crate::error::{Error, Result};
use crate::i18n::t;
use crate::json::{self as sj, FeedPage};
use crate::link::{SongLink, read_song_link};
use crate::lyrics::{AlignedWord, read_words};

/// Songs go to the trash, or are deleted, this many in one request.
const CLIPS_PER_REQUEST: usize = 20;
/// Timing a song's lyrics (v3) is asked about this often, for this long.
const ALIGN_EVERY: Duration = Duration::from_secs(2);
const ALIGN_WITHIN: Duration = Duration::from_secs(80);
/// The downbeats analysis is asked for this often, for this long, while it's still running.
const DOWNBEATS_EVERY: Duration = Duration::from_secs(2);
const DOWNBEATS_WITHIN: Duration = Duration::from_secs(60);

impl SunoApi {
    /// A page of the library (POST /api/feed/v3, as Suno's web library sends it).
    pub fn library_page(&self, query: &LibraryQuery) -> Result<FeedPage> {
        let mut body = json!({ "limit": 100, "filters": feed_filters(&query.library, query.search.as_deref()) });
        if let Some(cursor) = &query.cursor {
            body["cursor"] = json!(cursor);
        }
        sj::read_feed_page(&self.send(Method::POST, "/api/feed/v3", Some(&body))?)
    }

    /// Songs by id, two at a time (Suno only answers reliably for two).
    pub fn clips(&self, ids: &[&str]) -> Result<Vec<SunoClip>> {
        let mut result = Vec::new();
        for chunk in ids.chunks(2) {
            let list = chunk.iter().map(|id| escape(id)).collect::<Vec<_>>().join(",");
            result.extend(sj::read_feed_page(&self.send(Method::GET, &format!("/api/feed/?ids={list}"), None)?)?.clips);
        }
        Ok(result)
    }

    /// The song a shared link points to; None when Suno doesn't know it or won't show it.
    pub fn song_from_link(&self, link: &SongLink) -> Result<Option<SunoClip>> {
        let id = match link {
            SongLink::Id(id) => id.clone(),
            SongLink::Short(code) => match self.short_link_target(code)? {
                Some(id) => id,
                None => return Ok(None),
            },
        };
        match self.send(Method::GET, &format!("/api/clip/{}", escape(&id)), None) {
            Ok(reply) => Ok(sj::find_clips_by_id(&reply)?.into_iter().next()),
            Err(Error::Api { status: Some(403 | 404), .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// suno.com/s/{code} redirects to /song/{id}?sh={code}, or to / when the code means nothing.
    fn short_link_target(&self, code: &str) -> Result<Option<String>> {
        let response = crate::clerk::no_redirects_client().get(format!("{SITE}/s/{}", escape(code))).send().map_err(|e| {
            log::error!("A short link failed: {e}");
            cant_reach_suno()
        })?;
        let target = response.headers().get("location").and_then(|v| v.to_str().ok()).and_then(read_song_link);
        Ok(match target {
            Some(SongLink::Id(id)) => Some(id),
            _ => None,
        })
    }

    /// Your workspaces (GET /api/project/me), every page (20 at most), with "My Workspace" (id "default") first when
    /// Suno leaves it out.
    pub fn workspaces(&self) -> Result<Vec<Workspace>> {
        let mut list: Vec<Workspace> = Vec::new();
        for page in 1..=20 {
            let reply = match self.send(Method::GET, &format!("/api/project/me?page={page}&show_trashed=false"), None) {
                Ok(reply) => reply,
                // Suno doesn't say which page is the last, nor how it answers for one past it, so whatever goes wrong
                // after the first ends the list: some of your workspaces are better than none.
                Err(e) if page > 1 && !matches!(e, Error::SignInRequired(_)) => {
                    log::warn!("Workspaces end at page {}: {e}", page - 1);
                    break;
                }
                Err(e) => return Err(e),
            };
            let before = list.len();
            for workspace in read_workspaces(&sj::parse(&reply)?) {
                if list.iter().all(|w| w.id != workspace.id) {
                    list.push(workspace);
                }
            }
            if list.len() == before {
                break;
            }
        }
        if list.iter().all(|w| w.id != "default") {
            list.insert(0, Workspace { id: "default".into(), name: t("My Workspace"), songs: None });
        }
        Ok(list)
    }

    /// Adds songs to a workspace (POST /api/project/{id}/clips, answered 204), as Suno's web client does.
    pub fn add_to_workspace(&self, workspace_id: &str, clip_ids: &[&str]) -> Result<()> {
        for chunk in clip_ids.chunks(100) {
            self.send(Method::POST, &format!("/api/project/{}/clips", escape(workspace_id)), Some(&workspace_clips_body(chunk)))?;
        }
        Ok(())
    }

    /// Likes ("LIKE"), dislikes ("DISLIKE") or clears (None) the song: POST /api/gen/{id}/update_reaction_type/.
    /// Returns Suno's state now: "L", "D", or None once cleared.
    pub fn set_reaction(&self, clip_id: &str, reaction: Option<&str>) -> Result<Option<String>> {
        let body = json!({ "reaction": reaction, "recommendation_metadata": {} });
        let reply = self.send(Method::POST, &format!("/api/gen/{}/update_reaction_type/", escape(clip_id)), Some(&body))?;
        Ok(sj::try_read_string(&reply, "reaction_type"))
    }

    /// Changes what Suno shows for the song, whichever of these are given: its title, its lyrics, its style tags.
    pub fn set_details(&self, clip_id: &str, title: Option<&str>, lyrics: Option<&str>, tags: Option<&str>) -> Result<()> {
        let given = [("title", title), ("lyrics", lyrics), ("tags", tags)];
        let body: serde_json::Map<String, Value> = given.into_iter().filter_map(|(name, text)| Some((name.to_string(), json!(text?)))).collect();
        if body.is_empty() {
            return Ok(());
        }
        self.post_metadata(clip_id, &Value::Object(body))
    }

    /// POST /api/gen/{id}/set_metadata/ with the fields to change; the others stay as they are.
    pub(crate) fn post_metadata(&self, clip_id: &str, body: &Value) -> Result<()> {
        self.send(Method::POST, &metadata_path(clip_id), Some(body)).map(drop)
    }

    pub fn set_public(&self, clip_id: &str, public: bool) -> Result<()> {
        self.send(Method::POST, &format!("/api/gen/{}/set_visibility/", escape(clip_id)), Some(&json!({ "is_public": public }))).map(drop)
    }

    /// Whether others may cover and remix the song.
    pub fn set_remix_allowed(&self, clip_id: &str, allowed: bool) -> Result<()> {
        self.send(Method::POST, &format!("/api/clips/{}/toggle_remixes/", escape(clip_id)), Some(&json!({ "can_remix": allowed }))).map(drop)
    }

    /// Suno's own share link for the song (POST /api/share/link).
    pub fn share_link(&self, clip_id: &str) -> Result<String> {
        let reply = self.send(Method::POST, "/api/share/link", Some(&json!({ "content_type": "clip", "content_id": clip_id, "source": "web" })))?;
        sj::non_empty_string(&reply, "link").ok_or_else(|| Error::api(t("Suno gave no share link.")))
    }

    /// Tells Suno's recommendations to stop (or start again) suggesting songs like this one.
    pub fn set_not_interested(&self, clip_id: &str, not_interested: bool) -> Result<()> {
        let method = if not_interested { Method::POST } else { Method::DELETE };
        self.send(method, &format!("/api/recommend/feedback/song/{}", escape(clip_id)), Some(&json!({ "feedback_type": "not_interested" }))).map(drop)
    }

    /// Deletes songs for good (POST /api/clips/delete/); there's no undo. On a failure, how many of the songs
    /// (from the start) were deleted before it.
    pub fn delete_forever(&self, clip_ids: &[&str]) -> std::result::Result<(), (usize, Error)> {
        self.post_in_chunks(clip_ids, "/api/clips/delete/", delete_body)
    }

    /// Moves songs to Suno's trash, or back out of it. On a failure, how many of the songs (from the start)
    /// were moved before it.
    pub fn set_trashed(&self, clip_ids: &[&str], trashed: bool) -> std::result::Result<(), (usize, Error)> {
        self.post_in_chunks(clip_ids, "/api/gen/trash", |chunk| trash_body(chunk, trashed))
    }

    /// Posts the songs a few at a time, each request with the body made for its songs. On a failure, how many
    /// of the songs (from the start) went through before it.
    fn post_in_chunks(&self, clip_ids: &[&str], path: &str, body: impl Fn(&[&str]) -> Value) -> std::result::Result<(), (usize, Error)> {
        let mut done = 0;
        for chunk in clip_ids.chunks(CLIPS_PER_REQUEST) {
            self.send(Method::POST, path, Some(&body(chunk))).map_err(|e| (done, e))?;
            done += chunk.len();
        }
        Ok(())
    }

    /// The song's sung words with their times (GET /api/gen/{id}/aligned_lyrics/v2/); empty when Suno has none.
    pub fn aligned_words(&self, clip_id: &str) -> Result<Vec<AlignedWord>> {
        let reply = match self.send(Method::GET, &format!("/api/gen/{}/aligned_lyrics/v2/", escape(clip_id)), None) {
            Ok(reply) => reply,
            Err(e) if e.status() == Some(404) => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let root = sj::parse(&reply)?;
        Ok(root.get("aligned_words").and_then(Value::as_array).map(|words| read_words(words)).unwrap_or_default())
    }

    /// The song's timed words: Suno's stored ones, or, when it has none but the song has lyrics, a fresh timing
    /// of those lyrics with the newer route (v3), as Tin Pan 1 does.
    pub fn timed_words(&self, clip_id: &str) -> Result<Vec<AlignedWord>> {
        let stored = self.aligned_words(clip_id)?;
        if !stored.is_empty() {
            return Ok(stored);
        }
        let lyrics = self.clips(&[clip_id])?.into_iter().find(|c| c.id == clip_id).and_then(|c| c.lyrics().map(|l| l.trim().to_string())).unwrap_or_default();
        if lyrics.is_empty() {
            return Ok(stored);
        }
        match self.align_lyrics(clip_id, &lyrics) {
            Ok(words) => Ok(words),
            Err(e @ Error::SignInRequired(_)) => Err(e),
            Err(e) => {
                log::warn!("Timing the lyrics of {clip_id} (v3) didn't work: {e}");
                Ok(stored)
            }
        }
    }

    /// POST /api/gen/{id}/aligned_lyrics/v3 with the lyrics, then the same path until it answers with
    /// "alignment" (or state "error"); no words when it can't, or takes too long.
    fn align_lyrics(&self, clip_id: &str, lyrics: &str) -> Result<Vec<AlignedWord>> {
        let path = format!("/api/gen/{}/aligned_lyrics/v3", escape(clip_id));
        // None while Suno is still timing them.
        let timed = |reply: &Value| match reply.get("alignment").and_then(Value::as_array) {
            Some(words) => Some(read_words(words).into_iter().filter(|w| w.end < 6000.0).collect()),
            None => (reply.get("state").and_then(Value::as_str) == Some("error")).then(Vec::new),
        };
        let started = sj::parse(&self.send(Method::POST, &path, Some(&json!({ "lyrics": lyrics, "enable_augmentation": false })))?)?;
        if let Some(words) = timed(&started) {
            return Ok(words);
        }
        Ok(wait_for(ALIGN_EVERY, ALIGN_WITHIN, || Ok(timed(&self.poll(&path)?)))?.unwrap_or_default())
    }

    /// The song's tempo in beats per minute, from the beats Suno finds in it (GET /api/gen/{id}/downbeats, asked
    /// again while Suno is still looking); None when it found no steady tempo.
    pub fn downbeats_bpm(&self, clip_id: &str) -> Result<Option<u32>> {
        let path = format!("/api/gen/{}/downbeats", escape(clip_id));
        // None while Suno is still looking.
        let found = |reply: &Value| (!reply.is_null() && reply.get("state").and_then(Value::as_str) != Some("running")).then(|| tempo(reply));
        if let Some(bpm) = found(&sj::parse(&self.send(Method::GET, &path, None)?)?) {
            return Ok(bpm);
        }
        wait_for(DOWNBEATS_EVERY, DOWNBEATS_WITHIN, || Ok(found(&self.poll(&path)?)))?
            .ok_or_else(|| Error::api(t("Suno is still working out the tempo. Try again in a minute.")))
    }

    /// Shows or hides the list of remixes on the song's page.
    pub fn set_show_remixes(&self, clip_id: &str, show: bool) -> Result<()> {
        self.send(Method::POST, &format!("/api/clips/{}/toggle_show_remixes", escape(clip_id)), Some(&json!({ "show_remix": show }))).map(drop)
    }
}

/// The workspaces in one page of GET /api/project/me.
fn read_workspaces(root: &Value) -> Vec<Workspace> {
    let read = |p: &Value| {
        let id = match p.get("id")? {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let name = match p.get("name").and_then(Value::as_str).unwrap_or("") {
            "" if id == "default" => t("My Workspace"),
            "" => t("Untitled workspace"),
            name => name.to_string(),
        };
        (!id.is_empty()).then(|| Workspace { id, name, songs: p.get("clip_count").and_then(sj::as_int) })
    };
    root.get("projects").and_then(Value::as_array).into_iter().flatten().filter_map(read).collect()
}

/// Beats per minute from Suno's list of beats, each one's time first; None when they give no likely tempo.
fn tempo(reply: &Value) -> Option<u32> {
    let beats = reply.get("downbeats")?.as_array()?;
    let time = |beat: Option<&Value>| beat?.get(0)?.as_f64();
    let length = time(beats.last())? - time(beats.first())?;
    let bpm = (60.0 * (beats.len() - 1) as f64 / length).round();
    (length > 0.0 && (30.0..=300.0).contains(&bpm)).then_some(bpm as u32)
}

pub const ANY: &str = "Any";
pub const ONLY: &str = "True";
pub const HIDE: &str = "False";

/// Every on/off filter Suno's web library has (its bundle's default filter object), except bpm and key:
/// Suno's field name, whether it's sent as {"presence": value}, and its default.
pub const FEED_FILTERS: [(&str, bool, &str); 13] = [
    ("trashed", false, HIDE),
    ("stem", true, HIDE),
    ("fromStudioProject", true, HIDE),
    ("liked", false, ANY),
    ("public", false, ANY),
    ("upload", false, ANY),
    ("cover", true, ANY),
    ("extend", true, ANY),
    ("remaster", true, ANY),
    ("concat", true, ANY),
    ("persona", true, ANY),
    ("playlist", true, ANY),
    ("unlocked", false, ANY),
];

/// Suno's sort choices: id, field and direction.
const SORTS: [(&str, &str, &str); 4] = [
    ("newest", "created_at", "desc"),
    ("oldest", "created_at", "asc"),
    ("most-liked", "upvote_count", "desc"),
    ("least-liked", "upvote_count", "asc"),
];

fn valid<'a>(value: Option<&'a str>, fallback: &'a str) -> &'a str {
    value.filter(|v| [ANY, ONLY, HIDE].contains(v)).unwrap_or(fallback)
}

/// The filter object Suno's web library sends: every filter with an explicit value, as in its bundle's
/// default filter object. Hiding stems also hides their complements, as the web app does. Suno's server
/// fails (500) on a filter object missing these or with the presence ones unwrapped.
fn feed_filters(library: &LibraryConfig, search: Option<&str>) -> Value {
    let mut filters = serde_json::Map::new();
    filters.insert("disliked".into(), json!(valid(Some(&library.disliked), HIDE)));
    for (field, presence, default) in FEED_FILTERS {
        let value = valid(library.show.get(field).map(String::as_str), default);
        filters.insert(field.into(), if presence { json!({ "presence": value }) } else { json!(value) });
    }
    let stems = valid(library.show.get("stem").map(String::as_str), HIDE);
    filters.insert("stemComplement".into(), json!(if stems == HIDE { HIDE } else { ANY }));
    let (_, sort_by, direction) = SORTS.iter().find(|(id, _, _)| Some(*id) == library.sort.as_deref()).copied().unwrap_or(SORTS[0]);
    filters.insert("sort".into(), json!({ "sortBy": sort_by, "sortDirection": direction }));
    if !library.workspace_id.is_empty() {
        filters.insert("workspace".into(), json!({ "presence": "True", "workspaceId": library.workspace_id }));
    }
    if let Some(search) = search.map(str::trim).filter(|s| !s.is_empty()) {
        filters.insert("searchText".into(), json!(search));
    }
    Value::Object(filters)
}

/// The body Suno's web client sends to add songs to a workspace.
fn workspace_clips_body(clip_ids: &[&str]) -> Value {
    json!({ "update_type": "add", "metadata": { "clip_ids": clip_ids } })
}

fn delete_body(clip_ids: &[&str]) -> Value {
    json!({ "ids": clip_ids })
}

fn trash_body(clip_ids: &[&str], trashed: bool) -> Value {
    json!({ "clip_ids": clip_ids, "trash": trashed })
}

fn metadata_path(clip_id: &str) -> String {
    format!("/api/gen/{}/set_metadata/", escape(clip_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tempo_comes_from_the_first_and_last_beat() {
        let beats = |times: &[f64]| json!({ "state": "complete", "downbeats": times.iter().map(|t| json!([t, 1])).collect::<Vec<_>>() });
        assert_eq!(tempo(&beats(&[0.5, 1.0, 1.5, 2.0])), Some(120));
        for none in [beats(&[]), beats(&[1.0]), beats(&[1.0, 1.0]), beats(&[0.0, 60.0]), json!({}), json!({ "downbeats": [[], []] })] {
            assert_eq!(tempo(&none), None, "{none}");
        }
    }

    #[test]
    fn a_workspace_needs_an_id_and_gets_a_name() {
        let page = json!({ "projects": [{ "id": "default", "name": "", "clip_count": 3 }, { "id": 7 }, { "id": "w", "name": "Demos" }, { "id": "" }, { "name": "no id" }] });
        let read: Vec<_> = read_workspaces(&page).into_iter().map(|w| (w.id, w.name, w.songs)).collect();
        let expected = [("default", "My Workspace", Some(3)), ("7", "Untitled workspace", None), ("w", "Demos", None)];
        assert_eq!(read, expected.map(|(id, name, songs)| (id.to_string(), name.to_string(), songs)));
        assert!(read_workspaces(&json!({ "projects": null })).is_empty());
    }

    #[test]
    fn songs_go_to_a_workspace_in_suno_s_own_body() {
        assert_eq!(workspace_clips_body(&["a", "b"]), json!({ "update_type": "add", "metadata": { "clip_ids": ["a", "b"] } }));
    }

    #[test]
    fn deleting_trashing_and_details_keep_suno_s_bodies_and_path() {
        assert_eq!(delete_body(&["a", "b"]).to_string(), r#"{"ids":["a","b"]}"#);
        assert_eq!(trash_body(&["a"], true).to_string(), r#"{"clip_ids":["a"],"trash":true}"#);
        assert_eq!(trash_body(&["a", "b"], false).to_string(), r#"{"clip_ids":["a","b"],"trash":false}"#);
        assert_eq!(metadata_path("1a2b-3c"), "/api/gen/1a2b-3c/set_metadata/");
        assert_eq!(metadata_path("a b/c"), "/api/gen/a%20b%2Fc/set_metadata/");
    }

    #[test]
    fn the_filters_match_suno_web_librarys_shape() {
        let mut library = LibraryConfig::default();
        let f = feed_filters(&library, None);
        assert_eq!(f["stem"], json!({ "presence": "False" }));
        assert_eq!(f["trashed"], json!("False"));
        assert_eq!(f["stemComplement"], json!("False"));
        assert_eq!(f["sort"], json!({ "sortBy": "created_at", "sortDirection": "desc" }));
        assert_eq!(f.as_object().unwrap().len(), 16, "disliked, 13 filters, stemComplement and sort");
        library.show.insert("stem".into(), "Any".into());
        library.show.insert("liked".into(), "nonsense".into());
        library.sort = Some("most-liked".into());
        library.workspace_id = "w1".into();
        let f = feed_filters(&library, Some(" rain "));
        assert_eq!((f["stemComplement"].clone(), f["liked"].clone(), f["searchText"].clone()), (json!("Any"), json!("Any"), json!("rain")));
        assert_eq!(f["sort"]["sortBy"], json!("upvote_count"));
        assert_eq!(f["workspace"]["workspaceId"], json!("w1"));
    }
}

//! A Suno playlist, as Tin Pan 1 reads and says it.

use reqwest::Method;
use serde_json::{Value, json};

use crate::api::{SunoApi, escape};
use crate::clip::SunoClip;
use crate::error::{Error, Result};
use crate::i18n::{plural, t, tf};
use crate::json::{self as sj, as_int};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub description: String,
    pub is_public: bool,
    pub song_count: Option<i64>,
}

impl Playlist {
    pub fn read(p: &Value) -> Self {
        let text = |name: &str| p.get(name).and_then(Value::as_str).unwrap_or("").to_string();
        let id = match p.get("id") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(other) => other.to_string(),
        };
        let song_count = p.get("num_total_results").and_then(as_int).or_else(|| p.get("playlist_clips").and_then(Value::as_array).map(|c| c.len() as i64));
        Self { id, name: text("name"), description: text("description"), is_public: p.get("is_public").and_then(Value::as_bool) == Some(true), song_count }
    }

    pub fn display_name(&self) -> String {
        if self.name.trim().is_empty() { t("Untitled playlist") } else { self.name.trim().to_string() }
    }

    /// "Name, 12 songs", as the list says it.
    pub fn spoken_text(&self) -> String {
        match self.song_count {
            Some(n) => format!("{}, {}", self.display_name(), plural(n, "{0} song", "{0} songs")),
            None => self.display_name(),
        }
    }
}

/// The playlists in a GET /api/playlist/me reply made with show_trashed=true. Those Suno marks as not in the
/// trash are left out; unmarked ones are kept.
fn read_trashed(root: &Value) -> Vec<Playlist> {
    let Some(list) = root.get("playlists").and_then(Value::as_array) else { return Vec::new() };
    list.iter().filter(|p| p.is_object() && p.get("is_trashed").and_then(Value::as_bool) != Some(false)).map(Playlist::read).collect()
}

/// Whether a playlist change failed: Suno lists one or more failed items.
fn change_failed(json: &str) -> bool {
    let Ok(root) = serde_json::from_str::<Value>(if json.trim().is_empty() { "{}" } else { json }) else { return false };
    let count = |name: &str| match root.get(name) {
        Some(Value::Array(a)) => a.len() as i64,
        Some(v) => as_int(v).unwrap_or(0),
        None => 0,
    };
    count("failures") > 0
}

impl SunoApi {
    pub fn set_playlist_cover(&self, playlist_id: &str, uploaded: &str) -> Result<()> {
        let body = json!({ "metadata": { "cover_image_s3_id": format!("image_{uploaded}") } });
        self.send(Method::PATCH, &format!("/api/playlist/v2/{}", escape(playlist_id)), Some(&body)).map(drop)
    }

    pub fn set_playlist_liked(&self, playlist_id: &str, liked: bool) -> Result<()> {
        let body = json!({ "reaction": if liked { Some("LIKE") } else { None } });
        self.send(Method::POST, &format!("/api/playlist_reaction/{}/update_reaction_type/", escape(playlist_id)), Some(&body)).map(drop)
    }

    pub fn set_playlist_saved(&self, playlist_id: &str, saved: bool) -> Result<()> {
        self.send(if saved { Method::POST } else { Method::DELETE }, &format!("/api/playlist/v2/{}/save", escape(playlist_id)), None).map(drop)
    }

    /// A draft album ("lp" or "ep") from a playlist's songs; its id.
    pub fn create_album(&self, name: &str, description: &str, kind: &str, from_playlist: &str) -> Result<String> {
        let body = json!({
            "name": name, "description": description, "playlist_type": "album", "album_type": kind, "album_status": "draft",
            "creation_source": "playlist_make_album", "source_playlist_id": from_playlist,
        });
        let root = sj::parse(&self.send(Method::POST, "/api/playlist/create/", Some(&body))?)?;
        let id = |v: Option<&Value>| v.and_then(|v| v.get("id")).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        id(Some(&root))
            .or_else(|| id(root.get("metadata")))
            .or_else(|| id(root.get("playlist")))
            .ok_or_else(|| Error::api(t("Suno didn't say whether the album was made. Refresh playlists to check.")))
    }

    pub fn publish_album(&self, album_id: &str) -> Result<()> {
        self.send(Method::POST, &format!("/api/playlist/v2/{}/album/publish", escape(album_id)), Some(&json!({ "use_album_cover": true }))).map(drop)
    }

    /// Your playlists (GET /api/playlist/me), every page.
    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let mut result = Vec::new();
        for page in 1..=20 {
            let root = sj::parse(&self.send(Method::GET, &format!("/api/playlist/me?page={page}&show_trashed=false&show_sharelist=false"), None)?)?;
            let Some(list) = root.get("playlists").and_then(Value::as_array) else { break };
            let before = result.len();
            result.extend(list.iter().filter(|p| p.is_object()).map(Playlist::read));
            let total = root.get("num_total_results").and_then(sj::as_int).map_or(result.len(), |n| n as usize);
            if result.len() == before || result.len() >= total {
                break;
            }
        }
        Ok(result)
    }

    /// A playlist's songs (GET /api/playlist/{id}/), every page; without a total, until a page brings nothing new.
    pub fn playlist_songs(&self, playlist_id: &str) -> Result<Vec<SunoClip>> {
        let id = escape(playlist_id);
        let mut result: Vec<SunoClip> = Vec::new();
        for page in 1..=50 {
            let root = sj::parse(&self.send(Method::GET, &format!("/api/playlist/{id}/?page={page}"), None)?)?;
            let total = root.get("num_total_results").and_then(sj::as_int);
            let clips = root.get("playlist_clips").and_then(Value::as_array).map(|list| {
                list.iter().filter_map(|entry| SunoClip::from_value(entry.get("clip").unwrap_or(entry))).collect::<Vec<_>>()
            });
            let known: std::collections::HashSet<String> = result.iter().map(|c| c.id.clone()).collect();
            let added: Vec<SunoClip> = clips.unwrap_or_default().into_iter().filter(|c| !known.contains(&c.id)).collect();
            let none = added.is_empty();
            result.extend(added);
            if none || total.is_some_and(|t| result.len() as i64 >= t) {
                break;
            }
        }
        Ok(result)
    }

    pub fn create_playlist(&self, name: &str) -> Result<Playlist> {
        let root = sj::parse(&self.send(Method::POST, "/api/playlist/create/", Some(&json!({ "name": name })))?)?;
        let mut made = Playlist::read(&root);
        if made.id.is_empty() {
            return Err(Error::api(t("Suno didn't say whether the playlist was made. Refresh playlists to check.")));
        }
        if made.name.is_empty() {
            made.name = name.to_string();
        }
        made.song_count.get_or_insert(0);
        Ok(made)
    }

    pub fn rename_playlist(&self, playlist_id: &str, name: &str, description: &str) -> Result<()> {
        let reply = self.send(Method::POST, "/api/playlist/set_metadata", Some(&json!({ "playlist_id": playlist_id, "name": name, "description": description })))?;
        match sj::try_read_string(&reply, "moderation_error_message").filter(|m| !m.trim().is_empty()) {
            Some(why) => Err(Error::api(tf("Suno didn't accept that name: {0}", &[&why]))),
            None => Ok(()),
        }
    }

    pub fn trash_playlist(&self, playlist_id: &str) -> Result<()> {
        self.send(Method::POST, "/api/playlist/trash/", Some(&json!({ "playlist_id": playlist_id }))).map(drop)
    }

    /// Your playlists in the trash: GET /api/playlist/me with show_trashed=true, as Suno's trash page asks. Where
    /// Suno marks each playlist, only those in the trash are kept.
    pub fn trashed_playlists(&self) -> Result<Vec<Playlist>> {
        let root = sj::parse(&self.send(Method::GET, "/api/playlist/me?page=1&show_trashed=true&show_sharelist=false", None)?)?;
        Ok(read_trashed(&root))
    }

    /// POST /api/playlist/v2/{id}/trash with undo: the playlist comes back out of the trash.
    pub fn restore_playlist(&self, playlist_id: &str) -> Result<()> {
        let reply = self.send(Method::POST, &format!("/api/playlist/v2/{}/trash", escape(playlist_id)), Some(&json!({ "undo": true })))?;
        if sj::parse(if reply.trim().is_empty() { "{}" } else { &reply })?.get("success").and_then(Value::as_bool) == Some(false) {
            return Err(Error::api(t("Suno didn't restore the playlist.")));
        }
        Ok(())
    }

    pub fn add_to_playlist(&self, playlist_id: &str, clip_ids: &[&str]) -> Result<()> {
        self.change_tracks(playlist_id, "add", clip_ids, || t("Suno didn't add it to the playlist."))
    }

    pub fn remove_from_playlist(&self, playlist_id: &str, clip_ids: &[&str]) -> Result<()> {
        self.change_tracks(playlist_id, "remove", clip_ids, || t("Suno didn't remove it from the playlist."))
    }

    /// POST /api/playlist/v2/{id}/tracks/add or /remove, 100 songs at a time. `failed` is what to say when Suno
    /// lists songs it didn't change.
    fn change_tracks(&self, playlist_id: &str, change: &str, clip_ids: &[&str], failed: impl Fn() -> String) -> Result<()> {
        for chunk in clip_ids.chunks(100) {
            let reply = self.send(Method::POST, &tracks_path(playlist_id, change), Some(&tracks_body(chunk)))?;
            if change_failed(&reply) {
                return Err(Error::api(failed()));
            }
        }
        Ok(())
    }

    /// Moves a song to `index` (0 first) in the playlist.
    pub fn move_in_playlist(&self, playlist_id: &str, clip_id: &str, index: usize) -> Result<()> {
        let body = json!({ "positions": [{ "clip_id": clip_id, "index": index }] });
        self.send(Method::POST, &format!("/api/playlist/v2/{}/tracks/reorder-by-index", escape(playlist_id)), Some(&body)).map(drop)
    }
}

fn tracks_path(playlist_id: &str, change: &str) -> String {
    format!("/api/playlist/v2/{}/tracks/{change}", escape(playlist_id))
}

fn tracks_body(clip_ids: &[&str]) -> Value {
    json!({ "clip_ids": clip_ids })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_are_added_and_removed_with_suno_s_paths_and_body() {
        assert_eq!(tracks_path("p 1", "add"), "/api/playlist/v2/p%201/tracks/add");
        assert_eq!(tracks_path("p1", "remove"), "/api/playlist/v2/p1/tracks/remove");
        assert_eq!(tracks_body(&["a", "b"]).to_string(), r#"{"clip_ids":["a","b"]}"#);
    }

    #[test]
    fn reads_a_playlist_and_says_its_songs() {
        let p = Playlist::read(&serde_json::json!({"id": "p1", "name": "Mix", "num_total_results": "12", "is_public": true}));
        assert_eq!((p.id.as_str(), p.spoken_text(), p.is_public), ("p1", "Mix, 12 songs".to_string(), true));
        assert_eq!(Playlist::read(&serde_json::json!({"id": 7, "playlist_clips": [{}, {}]})).spoken_text(), "Untitled playlist, 2 songs");
    }

    #[test]
    fn trashed_playlists_leave_out_those_marked_not_trashed() {
        let root = serde_json::json!({ "playlists": [ { "id": "a", "is_trashed": true }, { "id": "b", "is_trashed": false }, { "id": "c" }, 5 ] });
        let ids: Vec<String> = read_trashed(&root).into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["a", "c"]);
        assert!(read_trashed(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn a_change_reports_any_failed_items() {
        assert!(change_failed(r#"{"failures": ["x"], "successes": []}"#));
        assert!(change_failed(r#"{"failures": ["x"], "successes": ["y"]}"#));
        assert!(!change_failed(""));
    }
}

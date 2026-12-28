//! Creator pages, Explore, contests and comments, read as Tin Pan 1 reads them. Most of these replies were
//! never captured whole, so each reader takes the fields it knows and skips the rest.

use reqwest::Method;
use serde_json::{Value, json};

use crate::api::{SITE, SunoApi, escape};
use crate::clip::SunoClip;
use crate::error::{Error, Result};
use crate::i18n::{group_digits, long_date, plural, t, tf};
use crate::json::{self as sj, as_int, clips_in};

fn first_text(obj: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| obj.get(*n).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
}

fn first_array<'a>(obj: &'a Value, names: &[&str]) -> Option<&'a Vec<Value>> {
    names.iter().find_map(|n| obj.get(*n).and_then(Value::as_array))
}

fn number(obj: &Value, names: &[&str]) -> i64 {
    names.iter().find_map(|n| obj.get(*n).and_then(as_int)).unwrap_or(0)
}

fn date(obj: &Value, names: &[&str]) -> Option<chrono::DateTime<chrono::Utc>> {
    names.iter().find_map(|n| {
        let text = obj.get(*n)?.as_str()?;
        chrono::DateTime::parse_from_rfc3339(text)
            .map(|d| d.with_timezone(&chrono::Utc))
            .ok()
            .or_else(|| chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f").ok().map(|d| d.and_utc()))
    })
}

/// POST /api/unified/search/omnisearch: the songs section's songs. The reply is a feed whose items are
/// sections (omnisearch_songs, _users, _playlists and more), each a feed of its own, as Suno's search page reads it.
fn read_omnisearch(root: &Value) -> Vec<SunoClip> {
    let items = root.get("feed").and_then(|f| f.get("items")).and_then(Value::as_array);
    let section = items.into_iter().flatten().find(|item| {
        first_text(item, &["content_id", "contentId"]).is_some_and(|id| id == "omnisearch_songs" || id.starts_with("omnisearch_songs:"))
    });
    section.map(clips_in).unwrap_or_default()
}

/// "https://suno.com/@ana?x=1", "@ana" and "ana" are all "ana".
pub fn creator_handle(text: &str) -> String {
    let text = text.trim();
    let text = text.rsplit_once('@').map_or(text, |(_, rest)| rest);
    text.split(['?', '#', '/']).next().unwrap_or("").trim().to_string()
}

/// GET /api/profiles/{handle}: who it is, their numbers and a page of their songs.
#[derive(Debug, Clone, Default)]
pub struct CreatorPage {
    pub handle: String,
    pub display_name: String,
    pub description: String,
    pub total_songs: i64,
    pub followers: i64,
    pub following: i64,
    pub plays: i64,
    pub songs: Vec<SunoClip>,
    /// Their public playlists, when the page lists them.
    pub playlists: Vec<crate::playlist::Playlist>,
}

impl CreatorPage {
    pub fn read(root: &Value, handle: &str) -> Self {
        if !root.is_object() {
            return Self { handle: handle.to_string(), ..Self::default() };
        }
        let stats = root.get("stats").filter(|s| s.is_object()).unwrap_or(root);
        let songs = match first_array(root, &["clips"]) {
            Some(list) => list.iter().filter_map(SunoClip::from_value).collect(),
            None => clips_in(root),
        };
        Self {
            handle: first_text(root, &["handle"]).unwrap_or_else(|| handle.to_string()),
            display_name: first_text(root, &["display_name"]).unwrap_or_default(),
            description: first_text(root, &["profile_description", "description", "bio"]).unwrap_or_default(),
            total_songs: number(root, &["num_total_clips", "clip_count"]),
            followers: number(stats, &["followers_count", "num_followers"]),
            following: number(stats, &["following_count", "num_following"]),
            plays: number(stats, &["play_count__sum"]),
            songs,
            playlists: first_array(root, &["playlists", "user_playlists"])
                .into_iter()
                .flatten()
                .filter(|l| l.is_object())
                .map(crate::playlist::Playlist::read)
                .filter(|l| !l.id.is_empty())
                .collect(),
        }
    }

    pub fn name(&self) -> String {
        if self.display_name.trim().is_empty() { format!("@{}", self.handle) } else { format!("{} (@{})", self.display_name, self.handle) }
    }

    /// The list's title: who it is and the numbers that matter.
    pub fn summary(&self) -> String {
        format!("{}: {}, {}", self.name(), plural(self.total_songs, "{0} song", "{0} songs"), plural(self.followers, "{0} follower", "{0} followers"))
    }

    pub fn info_lines(&self) -> Vec<String> {
        let mut lines = vec![self.name()];
        if !self.description.trim().is_empty() {
            lines.push(self.description.trim().to_string());
        }
        lines.push(tf("Songs: {0}", &[&self.total_songs]));
        lines.push(tf("Followers: {0}. Following: {1}.", &[&self.followers, &self.following]));
        if self.plays > 0 {
            lines.push(tf("Plays of all their songs: {0}", &[&group_digits(self.plays)]));
        }
        lines.push(tf("Link: {0}", &[&format!("{SITE}/@{}", self.handle)]));
        lines
    }
}

/// One of Explore's shelves of songs.
#[derive(Debug, Clone)]
pub struct ExploreShelf {
    pub title: String,
    pub songs: Vec<SunoClip>,
}

/// POST /api/unified/explore: feeds[] with feed_title and items. An item's content_item is a song, or itself a
/// feed (content_type "generic_feed") whose items are the songs: that one becomes a shelf of its own, so its
/// title ("Staff Picks") isn't lost. A shelf with no songs of its own isn't listed.
fn read_explore(root: &Value) -> (Vec<ExploreShelf>, Option<String>) {
    fn is_feed(item: &Value, content: &Value) -> bool {
        let generic = |v: &Value| v.get("content_type").and_then(Value::as_str) == Some("generic_feed");
        generic(item) || generic(content) || (content.get("items").is_some_and(Value::is_array) && first_text(content, &["feed_id", "feed_title"]).is_some())
    }
    fn add(feed: &Value, shelves: &mut Vec<ExploreShelf>, depth: u8) {
        let title = first_text(feed, &["feed_title", "title", "name", "label", "display_name"])
            .or_else(|| first_text(feed, &["feed_id", "id", "identifier"]))
            .unwrap_or_else(|| "Explore".to_string());
        let mut songs: Vec<SunoClip> = Vec::new();
        let mut nested = Vec::new();
        match feed.get("items").and_then(Value::as_array) {
            Some(items) => {
                for item in items.iter().filter(|i| i.is_object()) {
                    let content = item.get("content_item").filter(|c| c.is_object()).unwrap_or(item);
                    if depth < 2 && is_feed(item, content) {
                        nested.push(content);
                    } else {
                        for song in clips_in(content) {
                            if !songs.iter().any(|s| s.id == song.id) {
                                songs.push(song);
                            }
                        }
                    }
                }
            }
            None => songs = clips_in(feed),
        }
        if !songs.is_empty() {
            shelves.push(ExploreShelf { title, songs });
        }
        for inner in nested {
            add(inner, shelves, depth + 1);
        }
    }
    let mut shelves = Vec::new();
    if let Some(feeds) = first_array(root, &["feeds", "sections"]) {
        for feed in feeds.iter().filter(|f| f.is_object()) {
            add(feed, &mut shelves, 0);
        }
    }
    (shelves, first_text(root, &["next_cursor"]))
}

/// A Suno contest (GET /api/contests/).
#[derive(Debug, Clone)]
pub struct Contest {
    pub title: String,
    pub description: String,
    pub ends: Option<chrono::DateTime<chrono::Utc>>,
    pub entries: i64,
    pub base_clip_id: Option<String>,
}

impl Contest {
    pub fn spoken_text(&self) -> String {
        let mut text = self.title.clone();
        if let Some(ends) = self.ends {
            let day = long_date(ends.with_timezone(&chrono::Local).date_naive());
            text += ", ";
            text += &if ends < chrono::Utc::now() { tf("ended {0}", &[&day]) } else { tf("ends {0}", &[&day]) };
        }
        if self.entries > 0 {
            text += ", ";
            text += &plural(self.entries, "{0} entry", "{0} entries");
        }
        if !self.description.trim().is_empty() {
            text += ". ";
            text += self.description.trim();
        }
        text
    }
}

/// GET /api/contests/: {contests: [{title, description, end_time or ends_at, submission_count, base_clip_id}]}.
fn read_contests(root: &Value) -> Vec<Contest> {
    let list = match root {
        Value::Array(list) => Some(list),
        _ => first_array(root, &["contests", "results", "items"]),
    };
    list.into_iter()
        .flatten()
        .filter(|c| c.is_object())
        .map(|c| Contest {
            title: first_text(c, &["title", "name", "display_name"]).unwrap_or_default(),
            description: first_text(c, &["description", "subtitle"]).unwrap_or_default(),
            ends: date(c, &["end_time", "ends_at", "end_date"]),
            entries: number(c, &["submission_count", "num_submissions", "entry_count"]),
            base_clip_id: first_text(c, &["base_clip_id", "clip_id"]),
        })
        .filter(|c| !c.title.is_empty())
        .collect()
}

/// A comment on a song.
#[derive(Debug, Clone, PartialEq)]
pub struct Comment {
    pub author: String,
    pub text: String,
    pub likes: i64,
}

impl Comment {
    /// "Ana: Great song (3 likes)".
    pub fn spoken_text(&self) -> String {
        let head = if self.author.is_empty() { t("Someone") } else { self.author.clone() };
        let likes = if self.likes > 0 { format!(" ({})", plural(self.likes, "{0} like", "{0} likes")) } else { String::new() };
        format!("{head}: {}{likes}", self.text)
    }
}

/// GET /api/gen/{id}/comments: {results: [...], next_cursor}. Field names vary, so several are tried.
fn read_comments(root: &Value) -> (Vec<Comment>, Option<String>) {
    let list = match root {
        Value::Array(list) => Some(list),
        _ => first_array(root, &["results", "comments", "items"]),
    };
    let comments = list
        .into_iter()
        .flatten()
        .filter(|c| c.is_object())
        .filter_map(|c| {
            let text = first_text(c, &["content", "text", "body"])?;
            let user = c.get("user").filter(|u| u.is_object()).unwrap_or(c);
            Some(Comment {
                author: first_text(user, &["display_name", "user_display_name", "handle", "user_handle"]).unwrap_or_default(),
                text,
                likes: number(c, &["num_likes", "like_count", "upvote_count"]),
            })
        })
        .collect();
    (comments, first_text(root, &["next_cursor", "nextCursor", "cursor"]))
}

/// A song this one credits (a cover's original, the parts of an extension): its title, who made it and how.
#[derive(Debug, Clone, PartialEq)]
pub struct CreditedSong {
    pub clip_id: Option<String>,
    pub title: String,
    pub creator: Option<String>,
    pub relationship: Option<String>,
    pub deleted: bool,
}

impl CreditedSong {
    pub fn spoken_text(&self) -> String {
        let mut parts = vec![self.title.clone()];
        if let Some(creator) = &self.creator {
            parts.push(tf("by {0}", &[creator]));
        }
        if let Some(how) = self.relationship.as_deref().filter(|r| !r.is_empty()) {
            // Suno's short codes (COV) go in words; one not known says nothing.
            if let Some(words) = crate::family::relation_words(how).or_else(|| how.chars().any(|c| c.is_ascii_lowercase()).then(|| how.replace('_', " "))) {
                parts.push(words);
            }
        }
        if self.deleted {
            parts.push(t("deleted"));
        }
        parts.join(", ")
    }
}

/// GET /api/clips/{id}/attribution: source_clips with clip_id, title, user, relationship and is_deleted.
fn read_credits(root: &Value) -> Vec<CreditedSong> {
    first_array(root, &["source_clips"])
        .into_iter()
        .flatten()
        .filter(|s| s.is_object())
        .map(|s| {
            let user = s.get("user").filter(|u| u.is_object());
            CreditedSong {
                clip_id: first_text(s, &["clip_id"]),
                title: first_text(s, &["title"]).unwrap_or_else(|| t("Untitled song")),
                creator: user.and_then(|u| first_text(u, &["user_display_name"]).or_else(|| first_text(u, &["user_handle"]).map(|h| format!("@{h}")))),
                relationship: first_text(s, &["relationship"]),
                deleted: s.get("is_deleted").and_then(Value::as_bool) == Some(true),
            }
        })
        .collect()
}

/// A notification: who did what. Unread ones say "New" first.
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub title: String,
    pub message: String,
    pub is_read: bool,
}

impl Notification {
    pub fn spoken_text(&self) -> String {
        let text = match (self.title.is_empty(), self.message.is_empty()) {
            (true, _) => self.message.clone(),
            (false, true) => self.title.clone(),
            (false, false) => format!("{}: {}", self.title, self.message),
        };
        if self.is_read { text } else { tf("New: {0}", &[&text]) }
    }
}

/// notification/v3 gives the sentence in text[] pieces ("Ana", " liked ", "Rain"), with no title; v2 has a
/// title and a message.
fn read_notifications(root: &Value) -> Vec<Notification> {
    let list = match root {
        Value::Array(list) => Some(list),
        _ => first_array(root, &["notifications", "results", "items", "data"]),
    };
    list.into_iter()
        .flatten()
        .filter(|e| e.is_object())
        .map(|e| {
            let is_read = e.get("is_read").and_then(Value::as_bool) != Some(false);
            match e.get("text").and_then(Value::as_array) {
                Some(parts) => {
                    let joined: String = parts.iter().filter_map(|p| p.as_str().or_else(|| p.get("text").and_then(Value::as_str))).collect();
                    Notification { title: String::new(), message: joined.split_whitespace().collect::<Vec<_>>().join(" "), is_read }
                }
                None => Notification {
                    title: first_text(e, &["title", "heading", "type"]).unwrap_or_default(),
                    message: first_text(e, &["message", "body", "content", "text"]).unwrap_or_default(),
                    is_read,
                },
            }
        })
        .filter(|n| !n.title.is_empty() || !n.message.is_empty())
        .collect()
}

/// The id of the song another came from, from GET /api/clips/parent (shape not captured).
fn read_parent_id(root: &Value, child_id: &str) -> Option<String> {
    if let Some(clip) = clips_in(root).into_iter().find(|c| c.id != child_id) {
        return Some(clip.id);
    }
    if !root.is_object() {
        return None;
    }
    let id = first_text(root, &["parent_id", "parent_clip_id", "clip_id", "id"]).or_else(|| root.get("parent").and_then(|p| first_text(p, &["id", "clip_id"])));
    id.filter(|id| id != child_id)
}

/// Where a unified feed's next page starts, as Suno gave it; None at the end.
fn next_cursor(root: &Value) -> Option<Value> {
    let cursor = root.get("feed").unwrap_or(root).get("next_cursor")?;
    (!cursor.is_null() && cursor.as_str() != Some("")).then(|| cursor.clone())
}

impl SunoApi {
    /// Trending, as Suno's Explore page asks for it (POST /api/unified/feed with feed_id "trending").
    pub fn trending(&self) -> Result<Vec<SunoClip>> {
        let body = json!({ "feed_id": "trending", "cursor": null, "page_size": 50 });
        sj::find_clips(&self.send(Method::POST, "/api/unified/feed", Some(&body))?)
    }

    /// Suno's own search, across everyone's public songs, as its search page asks (POST /api/unified/search/omnisearch).
    pub fn search_suno(&self, term: &str) -> Result<Vec<SunoClip>> {
        let term: String = term.trim().chars().take(256).collect();
        Ok(read_omnisearch(&sj::parse(&self.send(Method::POST, "/api/unified/search/omnisearch", Some(&json!({ "term": term })))?)?))
    }

    /// Searches top community songs for a keyword and extracts the most frequent and highest-ranked style tags.
    pub fn search_community_styles(&self, term: &str) -> Result<Vec<String>> {
        let songs = self.search_suno(term)?;
        let mut counts: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
        for song in songs {
            for tag in song.style().split(',') {
                let clean = tag.trim().to_lowercase();
                if (2..=35).contains(&clean.chars().count()) && !clean.chars().all(|c| c.is_ascii_digit()) {
                    *counts.entry(clean).or_insert(0) += 1;
                }
            }
        }
        let mut ranked: Vec<(String, u32)> = counts.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Ok(ranked.into_iter().take(12).map(|(tag, _)| tag).collect())
    }

    /// Songs Suno picks to follow `seed_id`, as its player's autoplay asks: POST /api/queue/start with the song
    /// as the seed, then the "autoplay" feed.
    pub fn autoplay(&self, seed_id: &str) -> Result<Vec<SunoClip>> {
        let (_, device_id) = self.token(false)?;
        let start = json!({
            "device_id": device_id, "device_name": "Web", "container_type": "single",
            "seed_item": { "content_id": seed_id, "content_type": "clip" }, "injected_items": [], "override": true
        });
        self.send(Method::POST, "/api/queue/start", Some(&start))?;
        let feed = json!({ "feed_id": "autoplay", "cursor": null, "page_size": 30, "request_metadata": { "device_id": device_id } });
        sj::find_clips(&self.send(Method::POST, "/api/unified/feed", Some(&feed))?)
    }

    /// The songs this one was made from, as Suno credits them.
    pub(crate) fn credited_songs(&self, clip_id: &str) -> Result<Vec<CreditedSong>> {
        Ok(read_credits(&sj::parse(&self.send(Method::GET, &format!("/api/clips/{}/attribution", escape(clip_id)), None)?)?))
    }

    /// The songs this one credits, and how many remixes it has (with whether that number is Suno's cap).
    pub fn credits(&self, clip_id: &str) -> Result<(Vec<CreditedSong>, Option<i64>, bool)> {
        let id = escape(clip_id);
        let sources = self.credited_songs(clip_id)?;
        let (count, capped) = match self.send(Method::GET, &format!("/api/clips/remixes/count?clip_id={id}"), None).and_then(|r| sj::parse(&r)) {
            Ok(root) => (root.get("count").and_then(sj::as_int), root.get("is_capped").and_then(Value::as_bool) == Some(true)),
            Err(e @ Error::SignInRequired(_)) => return Err(e),
            Err(e) => {
                log::warn!("Remix count didn't load: {e}");
                (None, false)
            }
        };
        Ok((sources, count, capped))
    }

    /// Notifications: v3, or v2 where v3 isn't there.
    pub fn notifications(&self) -> Result<Vec<Notification>> {
        let reply = match self.send(Method::GET, "/api/notification/v3?include_hooks=true", None) {
            Err(Error::Api { status: Some(404 | 405), .. }) => {
                log::warn!("notification/v3 not available; using v2");
                self.send(Method::GET, "/api/notification/v2", None)?
            }
            other => other?,
        };
        Ok(read_notifications(&sj::parse(&reply)?))
    }

    /// Marks every notification up to now as read, then clears the unread count.
    pub fn mark_notifications_read(&self) -> Result<()> {
        let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
        self.send(Method::POST, "/api/notification/v2/read", Some(&json!({ "all": true, "before_datetime_utc": now })))?;
        if let Err(e) = self.send(Method::POST, "/api/notification/v2/clear-badge", None) {
            log::warn!("Notification count not cleared: {e}");
        }
        Ok(())
    }

    /// GET /api/profiles/{handle}, 20 songs a page, newest first. Both sort fields are required (422 without them).
    pub fn creator(&self, handle: &str, page: u32) -> Result<CreatorPage> {
        let handle = handle.trim().trim_start_matches('@');
        let reply = self.send(Method::GET, &format!("/api/profiles/{}?clips_sort_by=created_at&playlists_sort_by=created_at&page={page}", escape(handle)), None)?;
        Ok(CreatorPage::read(&sj::parse(&reply)?, handle))
    }

    /// A creator's page with up to five pages of their songs, as Tin Pan 1 loads it.
    pub fn creator_songs(&self, handle: &str) -> Result<CreatorPage> {
        let mut first: Option<CreatorPage> = None;
        let mut songs: Vec<SunoClip> = Vec::new();
        for page in 1..=5 {
            let p = self.creator(handle, page)?;
            let (count, before) = (p.songs.len(), songs.len());
            for song in &p.songs {
                if !songs.iter().any(|s| s.id == song.id) {
                    songs.push(song.clone());
                }
            }
            let total = p.total_songs;
            first.get_or_insert(p);
            if count < 20 || songs.len() == before || songs.len() as i64 >= total {
                break;
            }
        }
        let mut page = first.unwrap_or_default();
        page.songs = songs;
        Ok(page)
    }

    /// The songs you liked, yours and other people's: the library page's Liked row, which is the feed
    /// "liked_songs" of POST /api/unified/feed (the route Trending uses), every page (40 at most: 2,000 songs).
    /// When a later page doesn't load, the songs before it come back with why.
    pub fn liked_songs(&self) -> Result<(Vec<SunoClip>, Option<Error>)> {
        let mut songs: Vec<SunoClip> = Vec::new();
        let mut cursor = Value::Null;
        for _ in 0..40 {
            let body = json!({ "feed_id": "liked_songs", "cursor": cursor, "page_size": 50 });
            let root = match self.send(Method::POST, "/api/unified/feed", Some(&body)).and_then(|reply| sj::parse(&reply)) {
                Ok(root) => root,
                Err(e) if songs.is_empty() || matches!(e, Error::SignInRequired(_)) => return Err(e),
                Err(e) => return Ok((songs, Some(e))),
            };
            let known: std::collections::HashSet<String> = songs.iter().map(|s| s.id.clone()).collect();
            let before = songs.len();
            songs.extend(sj::clips_in(&root).into_iter().filter(|s| !known.contains(&s.id)));
            let Some(next) = next_cursor(&root).filter(|_| songs.len() > before) else { break };
            cursor = next;
        }
        Ok((songs, None))
    }

    /// POST /api/social/following-feed, newest first.
    pub fn following(&self) -> Result<Vec<SunoClip>> {
        let body = json!({ "page_size": 50, "ranking_method": "chronological", "result_type": "all" });
        sj::find_clips(&self.send(Method::POST, "/api/social/following-feed", Some(&body))?)
    }

    /// GET /api/profiles/listen-history: songs you played on Suno, newest first; each entry's content is the song.
    pub fn listen_history(&self) -> Result<Vec<SunoClip>> {
        sj::find_clips(&self.send(Method::GET, "/api/profiles/listen-history?limit=50", None)?)
    }

    /// Your Hooks (GET /api/video/hooks/user_hooks) or the Hooks you liked (/me/liked/v2), as the Library's tabs
    /// ask for them; the songs in them. Their reply's shape hasn't been seen yet, so songs are found at any depth.
    pub fn hooks(&self, liked: bool) -> Result<Vec<SunoClip>> {
        let path = if liked { "/api/video/hooks/me/liked/v2?start_index=0&page_size=50&user_handle=" } else { "/api/video/hooks/user_hooks?start_index=0&page_size=50&user_handle=" };
        sj::find_clips(&self.send(Method::GET, path, None)?)
    }

    /// GET /api/clips/get_similar/?id=, without the song itself.
    pub fn similar(&self, clip_id: &str) -> Result<Vec<SunoClip>> {
        self.other_songs(&format!("/api/clips/get_similar/?id={}", escape(clip_id)), clip_id)
    }

    /// GET /api/clips/remixes?clip_id=: covers and remixes others made of this song.
    pub fn remixes(&self, clip_id: &str) -> Result<Vec<SunoClip>> {
        self.other_songs(&format!("/api/clips/remixes?clip_id={}", escape(clip_id)), clip_id)
    }

    /// The songs a GET answers with, without the song it was asked about.
    fn other_songs(&self, path: &str, clip_id: &str) -> Result<Vec<SunoClip>> {
        let clips = sj::find_clips(&self.send(Method::GET, path, None)?)?;
        Ok(clips.into_iter().filter(|c| c.id != clip_id).collect())
    }

    /// The song this one was made from: its own details say so for covers, extensions and whole songs;
    /// otherwise GET /api/clips/parent?clip_id= (404 when there's none).
    pub fn original(&self, clip: &SunoClip) -> Result<Option<SunoClip>> {
        let id = match clip.metadata.as_ref().and_then(crate::clip::ClipMetadata::original_id) {
            Some(id) => Some(id),
            None => match self.send(Method::GET, &format!("/api/clips/parent?clip_id={}", escape(&clip.id)), None) {
                Ok(reply) => read_parent_id(&sj::parse(&reply)?, &clip.id),
                Err(Error::Api { status: Some(404), .. }) => None,
                Err(e) => return Err(e),
            },
        };
        match id {
            Some(id) => Ok(self.clips(&[id.as_str()])?.into_iter().next()),
            None => Ok(None),
        }
    }

    /// POST /api/unified/explore, up to 3 pages of shelves.
    pub fn explore(&self) -> Result<Vec<ExploreShelf>> {
        let mut shelves = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..3 {
            let (more, next) = read_explore(&sj::parse(&self.send(Method::POST, "/api/unified/explore", Some(&json!({ "cursor": cursor })))?)?);
            shelves.extend(more);
            if next.is_none() || next == cursor {
                break;
            }
            cursor = next;
        }
        Ok(shelves)
    }

    /// GET /api/contests/, with each contest's own song where it has one.
    pub fn contests(&self) -> Result<(Vec<Contest>, Vec<SunoClip>)> {
        let contests = read_contests(&sj::parse(&self.send(Method::GET, "/api/contests/", None)?)?);
        let ids: Vec<&str> = contests.iter().filter_map(|c| c.base_clip_id.as_deref()).collect();
        let songs = if ids.is_empty() { Vec::new() } else { self.clips(&ids)? };
        Ok((contests, songs))
    }

    /// GET /api/gen/{id}/comments, up to 10 pages.
    pub fn comments(&self, clip_id: &str) -> Result<Vec<Comment>> {
        let id = escape(clip_id);
        let mut result = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..10 {
            let path = match &cursor {
                Some(c) => format!("/api/gen/{id}/comments?cursor={}", escape(c)),
                None => format!("/api/gen/{id}/comments"),
            };
            let (comments, next) = read_comments(&sj::parse(&self.send(Method::GET, &path, None)?)?);
            let none = comments.is_empty();
            result.extend(comments);
            if none || next.as_deref().is_none_or(str::is_empty) || next == cursor {
                break;
            }
            cursor = next;
        }
        Ok(result)
    }

    pub fn post_comment(&self, clip_id: &str, text: &str) -> Result<()> {
        let body = json!({ "content": text, "parent_id": null, "entity_type": "clip", "track_timestamp": null });
        self.send(Method::POST, &format!("/api/gen/{}/comment", escape(clip_id)), Some(&body)).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn song(id: &str) -> Value {
        json!({ "id": id, "audio_url": format!("https://cdn1.suno.ai/{id}.mp3"), "title": id })
    }

    #[test]
    fn a_feed_goes_on_until_suno_gives_no_next_page() {
        assert_eq!(next_cursor(&json!({ "feed": { "next_cursor": "n" } })), Some(json!("n")));
        assert_eq!(next_cursor(&json!({ "next_cursor": 50 })), Some(json!(50)), "sent back in the form it came");
        for end in [json!({ "feed": { "next_cursor": null } }), json!({ "next_cursor": "" }), json!({ "feed": {} }), json!({})] {
            assert_eq!(next_cursor(&end), None, "{end}");
        }
    }

    #[test]
    fn notifications_read_both_shapes() {
        let list = read_notifications(&json!({ "notifications": [ { "text": ["Ana", " liked  ", { "text": "Rain" }], "is_read": false }, { "title": "Hi", "message": "there" }, {} ] }));
        assert_eq!(list.iter().map(Notification::spoken_text).collect::<Vec<_>>(), vec!["New: Ana liked Rain", "Hi: there"]);
    }

    #[test]
    fn credits_say_who_and_how() {
        let credits = read_credits(&json!({ "source_clips": [ { "clip_id": "c", "title": "Rain", "user": { "user_handle": "ana" }, "relationship": "cover_of" }, { "is_deleted": true } ] }));
        assert_eq!(credits.iter().map(CreditedSong::spoken_text).collect::<Vec<_>>(), vec!["Rain, by @ana, cover of", "Untitled song, deleted"]);
    }

    #[test]
    fn search_keeps_only_the_songs_section() {
        let root = json!({ "feed": { "items": [
            { "content_id": "omnisearch_top_result", "content_item": { "items": [ { "content_type": "clip", "content_item": song("top") } ] } },
            { "content_id": "omnisearch_songs", "content_item": { "feed_title": "Songs", "items": [ { "content_type": "clip", "content_item": song("a") }, { "content_type": "clip", "content_item": song("b") } ] } },
            { "content_id": "omnisearch_users", "content_item": { "items": [ { "content_item": { "handle": "ana", "clips": [song("u")] } } ] } }
        ] } });
        let ids: Vec<String> = read_omnisearch(&root).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["a", "b"]);
        assert!(read_omnisearch(&json!({ "feed": { "items": [] } })).is_empty());
    }

    #[test]
    fn handles_come_from_links_and_names() {
        assert_eq!(creator_handle("https://suno.com/@ana?x=1"), "ana");
        assert_eq!(creator_handle("@ana"), "ana");
        assert_eq!(creator_handle(" ana "), "ana");
    }

    #[test]
    fn explore_keeps_nested_shelves_and_skips_empty_ones() {
        let root = json!({ "feeds": [
            { "feed_title": "Hot", "items": [ { "content_item": song("a") }, { "content_item": { "content_type": "generic_feed", "feed_title": "Staff Picks", "items": [ { "content_item": song("b") } ] } } ] },
            { "feed_title": "Shortcuts", "items": [ { "content_item": { "link": "x" } } ] }
        ], "next_cursor": "n" });
        let (shelves, next) = read_explore(&root);
        let titles: Vec<&str> = shelves.iter().map(|s| s.title.as_str()).collect();
        assert_eq!((titles, next.as_deref()), (vec!["Hot", "Staff Picks"], Some("n")));
        assert_eq!(shelves[1].songs[0].id, "b");
    }

    #[test]
    fn creators_contests_comments_and_parents_read() {
        let page = CreatorPage::read(&json!({ "handle": "ana", "display_name": "Ana", "num_total_clips": 2, "stats": { "followers_count": 5 }, "clips": [song("a"), song("b")] }), "x");
        assert_eq!((page.summary(), page.songs.len()), ("Ana (@ana): 2 songs, 5 followers".to_string(), 2));
        let contests = read_contests(&json!({ "contests": [ { "title": "Remix it", "submission_count": 3, "base_clip_id": "c" }, { "title": "" } ] }));
        assert_eq!((contests.len(), contests[0].spoken_text()), (1, "Remix it, 3 entries".to_string()));
        let (comments, _) = read_comments(&json!({ "results": [ { "content": "Great", "user": { "display_name": "Bo" }, "num_likes": 1 }, { "content": "" } ] }));
        assert_eq!(comments.iter().map(Comment::spoken_text).collect::<Vec<_>>(), vec!["Bo: Great (1 like)"]);
        assert_eq!(read_parent_id(&json!({ "parent_id": "p" }), "c").as_deref(), Some("p"));
        assert_eq!(read_parent_id(&json!({ "clip_id": "c" }), "c"), None);
    }
}

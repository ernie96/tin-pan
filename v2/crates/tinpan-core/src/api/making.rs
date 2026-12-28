//! Making songs: generating, the edits that make a new song, videos, covers, stems and the lyrics tools.

use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};

use super::{SunoApi, escape, wait_for};
use crate::clip::SunoClip;
use crate::create::{GenerateRequest, LyricsDraft, LyricsResult, Persona, PersonaInfo, RemasterRequest};
use crate::error::{Error, Result};
use crate::i18n::{t, tf};
use crate::json as sj;
use crate::personas::PersonaList;

/// Lyrics Suno is writing are asked for this often, for this long.
const LYRICS_EVERY: Duration = Duration::from_secs(2);
const LYRICS_WITHIN: Duration = Duration::from_secs(60);

impl SunoApi {
    /// Your personas, for choosing one to sing a new song.
    pub fn personas(&self) -> Result<Vec<Persona>> {
        Ok(self.persona_list(PersonaList::Mine)?.into_iter().map(|p| Persona { name: p.display_name(), id: p.id }).collect())
    }

    /// None when Suno needs no captcha; otherwise 1 (hCaptcha) or 2 (Turnstile).
    pub fn captcha_needed(&self) -> Result<Option<i32>> {
        let check = match self.send(Method::POST, "/api/c/check", Some(&json!({ "ctype": "generation" }))) {
            Ok(check) => sj::parse(&check)?,
            // No captcha gate on this API version; just try.
            Err(Error::Api { status: Some(404 | 405), .. }) => return Ok(None),
            Err(e) => return Err(e),
        };
        if check.get("required").and_then(Value::as_bool) != Some(true) {
            return Ok(None);
        }
        Ok(Some(if check.get("captcha_version").and_then(sj::as_int) == Some(2) { 2 } else { 1 }))
    }

    /// Reads the persona and sets the request's task and source song for it. A persona whose details don't load
    /// is sent as it is, as Tin Pan 1 does.
    fn apply_persona(&self, request: &mut GenerateRequest, model_takes_voice: Option<bool>) -> Result<()> {
        let Some(id) = request.persona_id.clone() else { return Ok(()) };
        let mut persona = match self.send(Method::GET, &format!("/api/persona/get-persona/{}/", escape(&id)), None).and_then(|r| sj::parse(&r)) {
            Ok(root) => PersonaInfo::read(&root),
            Err(e @ Error::SignInRequired(_)) => return Err(e),
            Err(e) => {
                log::warn!("Persona {id} details didn't load ({e}); sending it without its source song");
                return Ok(());
            }
        };
        if let (Some(root), None) = (persona.root_clip_id.clone(), persona.root_duration) {
            match self.clips(&[root.as_str()]) {
                Ok(clips) => persona.root_duration = clips.iter().find(|c| c.id == root).and_then(SunoClip::duration),
                Err(e @ Error::SignInRequired(_)) => return Err(e),
                Err(e) => log::warn!("Persona source song length didn't load: {e}"),
            }
        }
        request.apply_persona(&persona, model_takes_voice)
    }

    /// POST /api/generate/v2-web/: the songs Suno started. The captcha token, when one is needed, is already on the request.
    pub fn generate(&self, mut request: GenerateRequest, model_takes_voice: Option<bool>) -> Result<Vec<SunoClip>> {
        self.apply_persona(&mut request, model_takes_voice)?;
        let reply = self.send(Method::POST, "/api/generate/v2-web/", Some(&request.body()))?;
        if sj::try_read_string(&reply, "status").is_some_and(|s| s.eq_ignore_ascii_case("error")) {
            return Err(Error::api(t("Suno turned this request down. Check the style and lyrics, then try again.")));
        }
        let clips = sj::read_feed_page(&reply)?.clips;
        if clips.is_empty() {
            return Err(Error::api(t("Suno didn't say whether it started. Refresh the library before trying again, so you don't pay twice.")));
        }
        Ok(clips)
    }

    /// POST /api/generate/upsample: the remastered songs Suno started.
    pub fn remaster(&self, request: &RemasterRequest) -> Result<Vec<SunoClip>> {
        let clips = sj::find_clips_by_id(&self.send(Method::POST, "/api/generate/upsample", Some(&request.body()))?)?;
        if clips.is_empty() {
            return Err(Error::api(t("Suno didn't say whether the remaster started. Refresh the library before trying again.")));
        }
        Ok(clips)
    }

    // ── Editing into a new song ─────────────────────────────────────────
    // Speed and reverse answer with the new clip; crop and fade with action_clip_id, the new clip's id, so a
    // stand-in follows it until the real one is read, as in Tin Pan 1.

    pub fn change_speed(&self, clip_id: &str, multiplier: f64, keep_pitch: bool, title: &str) -> Result<SunoClip> {
        let body = json!({ "clip_id": clip_id, "speed_multiplier": multiplier, "keep_pitch": keep_pitch, "title": title });
        new_clip(&self.send(Method::POST, "/api/clips/adjust-speed/", Some(&body))?)
    }

    pub fn reverse(&self, clip_id: &str, title: &str) -> Result<SunoClip> {
        new_clip(&self.send(Method::POST, "/api/clips/reverse-clip/", Some(&json!({ "clip_id": clip_id, "title": title })))?)
    }

    pub fn crop(&self, clip_id: &str, start: f64, end: f64, remove: bool, title: &str) -> Result<SunoClip> {
        let body = json!({ "crop_start_s": start, "crop_end_s": end, "is_crop_remove": remove, "title": title, "ui_surface": "song_actions" });
        action_clip(&self.send(Method::POST, &format!("/api/edit/crop/{}/", escape(clip_id)), Some(&body))?, title)
    }

    pub fn fade(&self, clip_id: &str, fade_in: Option<f64>, fade_out: Option<f64>, title: &str) -> Result<SunoClip> {
        let mut body = json!({ "title": title });
        if let Some(s) = fade_in.filter(|s| *s > 0.0) {
            body["fade_in_time"] = json!(s);
        }
        if let Some(s) = fade_out.filter(|s| *s > 0.0) {
            body["fade_out_time"] = json!(s);
        }
        action_clip(&self.send(Method::POST, &format!("/api/edit/fade/{}/", escape(clip_id)), Some(&body))?, title)
    }

    /// Make a video: Suno starts it; `video_status` says how it's going ("complete" brings its address).
    pub fn start_video(&self, clip_id: &str) -> Result<()> {
        self.send(Method::POST, &format!("/api/video/generate/{}/", escape(clip_id)), None).map(drop)
    }

    pub fn video_status(&self, clip_id: &str) -> Result<(String, Option<String>)> {
        let reply = self.send(Method::GET, &format!("/api/video/generate/{}/status/", escape(clip_id)), None)?;
        let reply = sj::parse_or_null(&reply);
        Ok((sj::string_in(&reply, "status").unwrap_or_default(), sj::string_in(&reply, "video_url").filter(|u| !u.is_empty())))
    }

    /// Make a persona: it keeps this song's voice and style for new songs.
    pub fn create_persona(&self, root_clip_id: &str, name: &str, description: &str, public: bool) -> Result<()> {
        let body = json!({ "root_clip_id": root_clip_id, "name": name, "description": description, "is_public": public });
        match sj::non_empty_string(&self.send(Method::POST, "/api/persona/create/", Some(&body))?, "id") {
            Some(_) => Ok(()),
            None => Err(Error::api(t("Suno didn't say whether the persona was made. Check your personas."))),
        }
    }

    /// Stems Suno already made from this song, page by page (20 pages at most).
    pub fn existing_stems(&self, clip_id: &str) -> Result<Vec<SunoClip>> {
        let id = escape(clip_id);
        let pages = sj::parse(&self.send(Method::GET, &format!("/api/clip/{id}/stems/pages"), None)?)?.get("pages").and_then(sj::as_int).unwrap_or(0);
        let mut ids: Vec<String> = Vec::new();
        for page in 0..pages.min(20) {
            let root = sj::parse(&self.send(Method::GET, &format!("/api/clip/{id}/stems?page={page}"), None)?)?;
            for stem in root.get("stems").and_then(Value::as_array).into_iter().flatten() {
                if let Some(sid) = stem.get("id").and_then(Value::as_str).filter(|s| !s.is_empty())
                    && !ids.iter().any(|i| i == sid)
                {
                    ids.push(sid.to_string());
                }
            }
        }
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let clips = self.clips(&refs)?;
        Ok(ids.iter().filter_map(|i| clips.iter().find(|c| c.id == *i).cloned()).collect())
    }

    /// Sets a song's cover: a picture uploaded to Suno, one at an address, or none (Suno's own again).
    pub fn set_song_cover(&self, clip_id: &str, uploaded: Option<&str>, url: Option<&str>) -> Result<()> {
        let body = match (uploaded, url) {
            (Some(id), _) => json!({ "image_s3_id": format!("image_{id}") }),
            (None, Some(url)) => json!({ "image_url": url }),
            (None, None) => json!({ "remove_image_cover": true }),
        };
        self.post_metadata(clip_id, &body)
    }

    /// Suno draws a picture from a description; its address.
    pub fn make_picture(&self, prompt: &str) -> Result<String> {
        sj::non_empty_string(&self.send(Method::POST, "/api/gen/prompt_image/", Some(&json!({ "prompt": prompt })))?, "image_url")
            .ok_or_else(|| Error::api(t("Suno didn't make a picture. Try another description.")))
    }

    /// My taste: Suno's own summary of what you make and like (GET /api/personalization/memory,
    /// generated_tldr), which it uses when a song is made with My taste. None when Suno has none yet.
    pub fn my_taste(&self) -> Result<Option<String>> {
        let reply = self.send(Method::GET, "/api/personalization/memory", None)?;
        Ok(sj::try_read_string(&reply, "generated_tldr").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
    }

    /// Get whole song: joins an extended song's parts into one.
    pub fn whole_song(&self, clip_id: &str) -> Result<Vec<SunoClip>> {
        Ok(new_clip(&self.send(Method::POST, "/api/generate/concat/v2/", Some(&json!({ "clip_id": clip_id })))?).into_iter().collect())
    }

    /// Splits a song into its stems (vocals, instruments).
    pub fn stems(&self, clip_id: &str) -> Result<Vec<SunoClip>> {
        sj::find_clips_by_id(&self.send(Method::POST, &format!("/api/edit/stems/{}", escape(clip_id)), Some(&json!({})))?)
    }

    /// Suno writes lyrics from a topic: POST /api/generate/lyrics/, then asked every few seconds until done.
    pub fn write_lyrics(&self, topic: &str) -> Result<LyricsResult> {
        let started: LyricsResult = serde_json::from_str(&self.send(Method::POST, "/api/generate/lyrics/", Some(&json!({ "prompt": topic })))?).unwrap_or_default();
        let Some(id) = started.id.filter(|i| !i.is_empty()) else { return Err(Error::api(t("Suno didn't start writing the lyrics."))) };
        let path = format!("/api/generate/lyrics/{}", escape(&id));
        let written = wait_for(LYRICS_EVERY, LYRICS_WITHIN, || {
            let result: LyricsResult = serde_json::from_value(self.poll(&path)?).unwrap_or_default();
            if let Some(why) = result.error_message.as_deref().filter(|m| !m.trim().is_empty()) {
                return Err(Error::api(tf("Suno couldn't write those lyrics: {0}", &[&why])));
            }
            match result.status.as_deref() {
                Some("complete") => Ok(Some(result)),
                Some("error") => Err(Error::api(t("Suno couldn't write lyrics for that topic."))),
                _ => Ok(None),
            }
        })?;
        written.ok_or_else(|| Error::api(t("Suno took too long writing the lyrics. Try again.")))
    }

    /// Style boost: Suno rewrites the style into a fuller description, using the lyrics as a hint.
    pub fn boost_style(&self, style: &str, lyrics: Option<&str>, instrumental: bool) -> Result<String> {
        let mut body = json!({ "original_tags": style, "is_instrumental": instrumental });
        if let Some(lyrics) = lyrics.filter(|l| !l.trim().is_empty()) {
            body["lyrics"] = json!(lyrics);
        }
        let boosted = sj::try_read_string(&self.send(Method::POST, "/api/prompts/upsample", Some(&body))?, "upsampled").unwrap_or_default();
        if boosted.trim().is_empty() {
            return Err(Error::api(t("Suno gave no boosted style.")));
        }
        Ok(boosted.trim().to_string())
    }

    pub fn style_ideas(&self) -> Result<Vec<String>> {
        Ok(crate::create::read_style_ideas(&sj::parse(&self.send(Method::GET, "/api/prompts/suggestions", None)?)?))
    }

    /// Change my lyrics: the same body Suno's lyrics editor sends when you ask it to change your lyrics.
    pub fn cowrite_lyrics(&self, lyrics: &str, instruction: &str, title: &str, style: &str) -> Result<String> {
        let body = json!({
            "selected": lyrics, "context_before": "", "context_after": "", "instruction": instruction,
            "title": title.chars().take(100).collect::<String>(), "style": style, "mode": "apply_user_request",
            "references": [], "num_variants": null, "lyricist_id": null,
            "metadata": { "lyrics_model": "default", "enable_thinking": false },
            "create_session_token": null, "lyrics_project_id": null,
        });
        let edited = sj::try_read_string(&self.send(Method::POST, "/api/generate/cowrite-lyrics/", Some(&body))?, "edited_lyrics").unwrap_or_default();
        if edited.trim().is_empty() {
            return Err(Error::api(t("Suno sent back no lyrics.")));
        }
        Ok(edited.trim().to_string())
    }

    /// GET /api/lyrics-projects?limit=50&sort=updated_at, following next_cursor, up to 10 pages.
    pub fn lyrics_drafts(&self) -> Result<Vec<LyricsDraft>> {
        let mut drafts = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..10 {
            let path = match &cursor {
                Some(c) => format!("/api/lyrics-projects?limit=50&sort=updated_at&cursor={}", escape(c)),
                None => "/api/lyrics-projects?limit=50&sort=updated_at".to_string(),
            };
            let (more, next) = crate::create::read_lyrics_drafts(&sj::parse(&self.send(Method::GET, &path, None)?)?);
            drafts.extend(more);
            if next.is_none() || next == cursor {
                break;
            }
            cursor = next;
        }
        Ok(drafts)
    }

    pub fn lyrics_draft_text(&self, draft_id: &str) -> Result<Option<String>> {
        Ok(crate::create::read_lyrics_draft_text(&sj::parse(&self.send(Method::GET, &format!("/api/lyrics-projects/{}", escape(draft_id)), None)?)?))
    }

    /// A new draft holding `lyrics`: made, then its words saved (Suno's flush takes the whole lyrics).
    pub fn new_lyrics_draft(&self, title: &str, lyrics: &str) -> Result<()> {
        let name = crate::create::draft_title(title);
        let reply = self.send(Method::POST, "/api/lyrics-projects", Some(&json!({ "title": name })))?;
        let id = sj::non_empty_string(&reply, "id").ok_or_else(|| Error::api(t("Suno didn't make the draft.")))?;
        self.save_lyrics_draft(&id, lyrics)
    }

    pub fn save_lyrics_draft(&self, draft_id: &str, lyrics: &str) -> Result<()> {
        self.send(Method::POST, &format!("/api/lyrics-projects/{}/flush", escape(draft_id)), Some(&json!({ "lyrics": lyrics }))).map(drop)
    }

    pub fn rename_lyrics_draft(&self, draft_id: &str, title: &str) -> Result<()> {
        self.send(Method::PATCH, &format!("/api/lyrics-projects/{}", escape(draft_id)), Some(&json!({ "title": crate::create::draft_title(title) }))).map(drop)
    }

    pub fn delete_lyrics_draft(&self, draft_id: &str) -> Result<()> {
        self.send(Method::DELETE, &format!("/api/lyrics-projects/{}", escape(draft_id)), None).map(drop)
    }
}

fn new_clip(json: &str) -> Result<SunoClip> {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| SunoClip::from_value(&v))
        .filter(|c| !c.id.is_empty())
        .ok_or_else(no_song_named)
}

fn no_song_named() -> Error {
    Error::api(t("Suno didn't say which song it made. Refresh the library to check."))
}

/// A stand-in for the clip a crop or fade is making, until the watcher reads the real one.
fn action_clip(json: &str, title: &str) -> Result<SunoClip> {
    match sj::try_read_string(json, "action_clip_id").map(|id| id.trim().to_string()).filter(|id| !id.is_empty()) {
        Some(id) => Ok(SunoClip { id, title: Some(title.to_string()), status: Some("submitted".into()), ..SunoClip::default() }),
        None => Err(no_song_named()),
    }
}

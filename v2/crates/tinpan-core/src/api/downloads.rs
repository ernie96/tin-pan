//! Song files: Suno's own downloads, and the song's file for playing and the free download.

use std::thread;
use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};

use super::{HOSTS, SunoApi, cant_reach_suno, describe_failure, escape};
use crate::clip::SunoClip;
use crate::drm;
use crate::error::{Error, Result};
use crate::i18n::{t, tf};
use crate::json as sj;

/// Suno's WAV file and its own downloads take a while to be made: asked about this often, this many times
/// (3 minutes).
const PREPARING_EVERY: Duration = Duration::from_secs(2);
const PREPARING_TRIES: u32 = 90;

impl SunoApi {
    /// Saves a file from Suno's file host to `path`: under another name until it's whole, so a broken download
    /// never looks finished. Only https addresses are used.
    pub fn download_to(&self, url: &str, path: &std::path::Path) -> Result<()> {
        if !url.to_ascii_lowercase().starts_with("https://") {
            return Err(Error::api(t("Suno gave a download address this app won't use.")));
        }
        let mut response = self.http.get(url).timeout(Duration::from_secs(30 * 60)).send().map_err(|e| {
            log::warn!("Download from {}: {e}", url.split('/').nth(2).unwrap_or(""));
            cant_reach_suno()
        })?;
        let status = response.status().as_u16();
        if !response.status().is_success() {
            return Err(download_failed(status));
        }
        write_file(path, |file| response.copy_to(file).map(drop).map_err(std::io::Error::other))
    }

    /// The song's own file, through the free route Tin Pan 1's downloads use: the unencrypted file as it
    /// is, or the encrypted one decrypted here. Uses none of the account's downloads. The file is named after
    /// what it turned out to be (an MP3 or WAV, say, where an M4A was expected); the path it was saved at
    /// comes back.
    pub fn download_free(&self, clip: &SunoClip, path: &std::path::Path) -> Result<std::path::PathBuf> {
        let data = self.song_audio(clip)?;
        let path = drm::path_for_container(path, drm::detect_container(&data));
        write_file(&path, |file| std::io::Write::write_all(file, &data))?;
        Ok(path)
    }

    /// Suno's WAV of the song: asks for it to be made, then waits until it's there (up to 3 minutes).
    pub fn wav_url(&self, clip_id: &str) -> Result<String> {
        let id = escape(clip_id);
        let mut requested = false;
        for _ in 0..PREPARING_TRIES {
            let reply = self.send(Method::GET, &format!("/api/gen/{id}/wav_file/"), None)?;
            if let Some(url) = sj::non_empty_string(&reply, "wav_file_url") {
                return Ok(url);
            }
            if !requested {
                self.send(Method::POST, &format!("/api/gen/{id}/convert_wav/"), Some(&json!({})))?;
                requested = true;
            }
            thread::sleep(PREPARING_EVERY);
        }
        Err(Error::api(t("Suno took too long making the WAV file. Try again later.")))
    }

    /// Spends one of the plan's downloads on the song (POST /api/download/authorize), for Suno's own download.
    pub fn authorize_download(&self, clip_id: &str) -> Result<()> {
        let reply = self.send(Method::POST, "/api/download/authorize", Some(&json!({ "item_id": clip_id, "item_type": "clip" })))?;
        let ok = serde_json::from_str::<Value>(&reply).ok().and_then(|v| v.get("ok").and_then(Value::as_bool)) == Some(true);
        if ok { Ok(()) } else { Err(Error::api(t("Suno didn't confirm the download. Check your downloads left with Shift+F2."))) }
    }

    /// Suno's own download of the song in `format`: waits while Suno prepares it, then gives its address.
    /// Suno Studio accounts use Studio's route.
    pub fn prepare_download(&self, clip_id: &str, format: &str, studio: bool) -> Result<String> {
        let path = if studio {
            format!("/api/studio/clip/{}/download?format={}", escape(clip_id), escape(format))
        } else {
            format!("/api/download/clip/{}?format={}", escape(clip_id), escape(format))
        };
        for _ in 0..PREPARING_TRIES {
            let reply = sj::parse_or_null(&self.send(Method::GET, &path, None)?);
            let status = sj::string_in(&reply, "status");
            let reason = sj::string_in(&reply, "reason");
            if let (Some("ready"), Some(url)) = (status.as_deref(), sj::string_in(&reply, "download_url").filter(|u| !u.is_empty())) {
                return Ok(url);
            }
            let waiting = matches!(status.as_deref(), Some("processing" | "rate_limited")) || reason.as_deref() == Some("rate_limited");
            if !waiting {
                let detail = sj::string_in(&reply, "detail").or(reason).filter(|d| !d.trim().is_empty());
                return Err(Error::api(match detail {
                    Some(detail) => tf("Suno couldn't prepare that download: {0}", &[&detail]),
                    None => t("Suno couldn't prepare that download."),
                }));
            }
            thread::sleep(PREPARING_EVERY);
        }
        Err(Error::api(t("Suno took too long preparing the download. Try again later.")))
    }

    /// The song's file, for playing it, by the same route as Tin Pan 1's free downloads (which work):
    /// an unencrypted progressive file as it is; otherwise the song's own encrypted file address (from
    /// its media_urls, then the rights reply, then the CDN's usual one) decrypted with the content-rights
    /// key. Uses none of the account's downloads.
    pub fn song_audio(&self, clip: &SunoClip) -> Result<Vec<u8>> {
        let (media_url, encrypted) = drm::pick_media_url(clip);
        if !encrypted && !drm::is_forbidden_decoy(Some(&media_url)) {
            match self.fetch_file(&media_url) {
                Ok(data) => return Ok(data),
                Err(e) if e.status() == Some(403) => log::warn!("The unencrypted file of {} was refused; using the encrypted one", clip.id),
                Err(e) => return Err(e),
            }
        }
        let (rights, token) = self.fetch_rights(&clip.id)?;
        let url = Some(media_url)
            .filter(|u| encrypted && !drm::is_forbidden_decoy(Some(u)))
            .or_else(|| rights.media_url.clone().filter(|u| !drm::is_forbidden_decoy(Some(u))))
            .unwrap_or_else(|| drm::default_media_url(&clip.id));
        let (key, iv) = drm::unwrap_rights(&rights, &clip.id, Some(&token))?;
        drm::unlock(self.fetch_file(&url)?, &key, &iv)?.ok_or_else(|| Error::api(t("Suno's song file didn't decode.")))
    }

    /// A file from Suno's file host (no sign-in needed there).
    pub(crate) fn fetch_file(&self, url: &str) -> Result<Vec<u8>> {
        let host = url.split('/').nth(2).unwrap_or("");
        let response = self.http.get(url).timeout(Duration::from_secs(60)).send().map_err(|e| {
            log::warn!("Song file from {host}: {e}");
            cant_reach_suno()
        })?;
        let status = response.status().as_u16();
        if !response.status().is_success() {
            log::warn!("Song file from {host} answered {status}");
            return Err(download_failed(status));
        }
        Ok(response.bytes().map_err(|_| cant_reach_suno())?.to_vec())
    }

    /// The song's content rights, and the token they were asked for with, which unlocks them. Turned down, it asks
    /// once more with a fresh token, as every other request does.
    fn fetch_rights(&self, clip_id: &str) -> Result<(drm::SunoRights, String)> {
        let (token, device_id) = self.token(false)?;
        match self.ask_rights(clip_id, &token, &device_id) {
            Err(e) if matches!(e.status(), Some(401 | 403)) => {
                let (token, device_id) = self.token(true)?;
                Ok((self.ask_rights(clip_id, &token, &device_id)?, token))
            }
            other => Ok((other?, token)),
        }
    }

    fn ask_rights(&self, clip_id: &str, token: &str, device_id: &str) -> Result<drm::SunoRights> {
        let shapes = [
            json!({ "content_params": { "content_id": clip_id, "content_type": "clip" } }),
            json!({ "content_id": clip_id, "content_type": "clip" }),
            json!({ "content_id": clip_id }),
        ];
        let mut last_status = None;
        for host in self.host_order() {
            for body in &shapes {
                let request = self
                    .request(Method::POST, &format!("{host}/api/mango/rights"), token, device_id, host == HOSTS[0])
                    .header("Content-Type", "application/json")
                    .body(body.to_string());
                let response = match request.send() {
                    Ok(response) => response,
                    // No other body will get through to this host either.
                    Err(e) => {
                        log::warn!("Content rights from {host}: {e}");
                        break;
                    }
                };
                let status = response.status().as_u16();
                // Asking on, in another shape or elsewhere, only makes Suno's wait longer.
                if status == 429 {
                    log::warn!("Content rights for {clip_id}: too many requests");
                    return Err(Error::api_status(describe_failure(status, ""), status));
                }
                last_status = Some(status);
                if !response.status().is_success() {
                    continue;
                }
                if let Some(rights) = response.text().ok().and_then(|text| drm::parse_rights(&text, clip_id)) {
                    return Ok(rights);
                }
            }
        }
        let Some(status) = last_status else { return Err(cant_reach_suno()) };
        log::warn!("No content rights for {clip_id} (last answer {status})");
        // "The download failed (200)" would say nothing: Suno answered, without a key.
        Err(if status < 300 { Error::api(t("Suno didn't send the key for this song's free file.")) } else { download_failed(status) })
    }
}

fn download_failed(status: u16) -> Error {
    Error::api_status(tf("The download failed ({0}).", &[&status]), status)
}

fn write_file(path: &std::path::Path, write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>) -> Result<()> {
    crate::files::write_whole(path, write).map_err(|e| {
        log::warn!("Couldn't save a download: {e}");
        Error::Io(t("Couldn't save the file. Check the download folder in Settings."))
    })
}

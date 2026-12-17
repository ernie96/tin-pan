//! Suno's newer pictures (its Visuals page), for a song's cover: POST /api/visual/generations, then the same
//! address is asked until it's done. One request makes two takes; the first that came out is used.

use std::thread;
use std::time::{Duration, Instant};

use reqwest::Method;
use serde_json::{Value, json};

use crate::api::{SunoApi, escape};
use crate::error::{Error, Result};
use crate::i18n::t;
use crate::json as sj;

const WAIT: Duration = Duration::from_secs(180);
const BETWEEN: Duration = Duration::from_secs(3);

/// The qualities Suno offers: its model, and the words with what each cost on 2026-12-17.
pub const QUALITIES: [(&str, &str); 3] = [
    ("image-1", "Suno's newer pictures, Fast (1 credit)"),
    ("image-2", "Suno's newer pictures, Standard (25 credits)"),
    ("image-4", "Suno's newer pictures, Max (50 credits)"),
];

/// A finished picture and the credits Suno took for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub url: String,
    pub credits: Option<i64>,
}

/// None while it's still being drawn.
fn read_picture(root: &Value) -> Option<Result<Picture>> {
    let status = root.get("status").and_then(Value::as_str).unwrap_or("");
    if matches!(status, "queued" | "running" | "pending" | "processing" | "") {
        return None;
    }
    let url = root.get("takes").and_then(Value::as_array).into_iter().flatten().find_map(|take| take.get("asset")?.get("url")?.as_str().filter(|u| u.starts_with("https://")));
    Some(match url {
        Some(url) => Ok(Picture { url: url.into(), credits: root.get("credits").and_then(|c| c.get("charged")).and_then(sj::as_int) }),
        None => Err(Error::api(t("Suno didn't make a picture. Try another description."))),
    })
}

impl SunoApi {
    /// Draws a square picture from a description with one of QUALITIES' models.
    pub fn draw_picture(&self, prompt: &str, model: &str) -> Result<Picture> {
        let body = json!({ "prompt": prompt, "model": model, "idempotencyKey": uuid::Uuid::new_v4().to_string(), "aspect": "1:1", "task": "text_to_image" });
        let started = self.send(Method::POST, "/api/visual/generations", Some(&body))?;
        let id = sj::non_empty_string(&started, "id").ok_or_else(|| Error::api(t("Suno didn't make a picture. Try another description.")))?;
        let until = Instant::now() + WAIT;
        while Instant::now() < until {
            thread::sleep(BETWEEN);
            match self.send(Method::GET, &format!("/api/visual/generations/{}", escape(&id)), None).and_then(|r| sj::parse(&r)) {
                Ok(root) => {
                    if let Some(done) = read_picture(&root) {
                        return done;
                    }
                }
                Err(e @ Error::SignInRequired(_)) => return Err(e),
                Err(e) => log::warn!("The picture's progress didn't load: {e}"),
            }
        }
        Err(Error::api(t("Suno is taking too long with the picture. It may still turn up on Suno's Visuals page.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_waits_then_takes_the_first_that_came_out() {
        assert!(read_picture(&json!({ "status": "running", "takes": [{ "status": "pending" }] })).is_none());
        let done = json!({ "status": "succeeded", "credits": { "charged": 1 }, "takes": [{ "status": "failed" }, { "asset": { "url": "https://cdn1.suno.ai/visual/a.jpg" } }] });
        assert_eq!(read_picture(&done).unwrap().unwrap(), Picture { url: "https://cdn1.suno.ai/visual/a.jpg".into(), credits: Some(1) });
        assert!(read_picture(&json!({ "status": "failed", "takes": [] })).unwrap().is_err());
    }
}

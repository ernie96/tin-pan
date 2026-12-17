//! Suno Studio: joining songs into one in a project of their own.

use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::api::{SunoApi, escape};
use crate::error::{Error, Result};
use crate::i18n::t;
use crate::json as sj;

/// The beats a second the joined songs are laid out at. Any steady number does: each song keeps its own length.
const BEATS_A_SECOND: f64 = 2.0;

/// An empty audio track, as Studio adds one.
pub(crate) fn audio_track() -> Value {
    json!({
        "type": "audio",
        "id": uuid::Uuid::new_v4().to_string(),
        "input": null,
        "color": "#02AF4A",
        "name": "Audio Track",
        "clips": [],
        "clipCreationIntents": [],
        "height": 86,
        "solo": false,
        "mute": false,
        "arm": false,
        "amplitude": 1.0,
        "balance": 0.0,
        "instrument": { "type": "song" },
        "soloTakeLaneId": null,
        "takeLanesExpanded": false,
        "takeLanes": [],
        "signalChain": [],
        "routingMode": "linear"
    })
}

/// The arrangement a new project starts with on Suno's site (a new project comes without one), with one track.
fn new_arrangement() -> Map<String, Value> {
    let state = json!({
        "amplitude": 1,
        "sections": {},
        "lyricsCorrectionsByClipId": {},
        "metronome": { "enabled": false, "amplitude": 1 },
        "midiNotePreviewEnabled": true,
        "timing": { "type": "manual", "bps": BEATS_A_SECOND, "lockBPS": true, "bpsAutomation": [] },
        "timeSignatureChanges": [{ "startBeats": 0, "subdivisionsPerBar": 4, "beatsPerSubdivision": 1 }],
        "tracks": [audio_track()],
        "actors": {},
        "loop": { "enabled": false, "startBeats": 0, "endBeats": 0 },
        "songFadeInBeats": 0,
        "songFadeOutBeats": 0,
        "masterSignalChain": [],
        "midiControllerSignalChain": [],
        "masterRoutingMode": "linear",
        "routing": {}
    });
    match state {
        Value::Object(state) => state,
        _ => Map::new(),
    }
}

impl SunoApi {
    /// Places songs (their ids and lengths in seconds) one after another in a new Studio project and exports
    /// them as one; the new song's id. A new project, since a song's own may hold an arrangement you made.
    pub fn join_songs(&self, title: &str, parts: &[(String, f64)], on_progress: &dyn Fn(&str)) -> Result<String> {
        on_progress(&t("Arranging the song in Suno Studio."));
        let created = self.send(Method::POST, &format!("/api/studio/create-project?title={}", escape(title)), None)?;
        let project_id = sj::non_empty_string(&created, "id").ok_or_else(|| Error::api(t("Suno didn't create a Studio project.")))?;
        self.arrange_and_render(&project_id, new_arrangement(), title, parts, on_progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_arrangement_has_one_empty_track_at_a_steady_tempo() {
        let state = new_arrangement();
        assert_eq!((state["tracks"].as_array().map(Vec::len), state["tracks"][0]["type"].as_str()), (Some(1), Some("audio")));
        assert_eq!((state["timing"]["type"].as_str(), state["timing"]["bps"].as_f64()), (Some("manual"), Some(2.0)));
    }
}

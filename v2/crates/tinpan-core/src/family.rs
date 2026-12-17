//! A song's family tree: the songs it was made from, and the ones those were made from, back to the first,
//! then the songs made from it. Suno answers one step at a time (GET /api/clips/{id}/attribution), so the tree
//! is walked song by song.

use std::collections::HashSet;

use crate::api::SunoApi;
use crate::clip::SunoClip;
use crate::discover::CreditedSong;
use crate::error::{Error, Result};
use crate::i18n::{plural, t, tf};

/// The most songs looked up for one tree, so a long chain of covers can't go on forever.
const MOST_LOOKUPS: usize = 60;

/// How a song came from another, in words, from Suno's code for it (seen on an account's own songs,
/// 2026-12-17). None for a code not known, so it's left out rather than read as letters.
pub fn relation_words(code: &str) -> Option<String> {
    Some(match code.trim().to_ascii_uppercase().as_str() {
        "COV" | "COVER" => t("cover"),
        "EX" | "EXT" | "EXTEND" => t("extension"),
        "CON" => t("joined into a whole song"),
        "INF" => t("section replaced"),
        "MA" | "MASHUP" => t("mashup"),
        "SA" | "SAMPLE" => t("sample"),
        "ST" | "STEM" => t("stem"),
        "UND" => t("instrumental added"),
        "OVR" => t("vocals added"),
        "RSP" => t("made in Studio"),
        _ => return None,
    })
}

/// A song further up the tree, and how many steps back it is (1 for a song this one was made from directly).
#[derive(Debug, Clone, PartialEq)]
pub struct Ancestor {
    pub song: CreditedSong,
    pub back: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Family {
    /// Each song followed by the ones it was made from itself.
    pub ancestors: Vec<Ancestor>,
    pub children: Vec<SunoClip>,
    /// Whether the tree goes further back than was looked up.
    pub cut: bool,
}

/// A line of the tree, and the song it opens (its id and title), when it's still on Suno.
pub type FamilyLine = (String, Option<(String, String)>);

impl Family {
    /// The tree as a list to step through.
    pub fn lines(&self) -> Vec<FamilyLine> {
        let mut lines = Vec::new();
        if self.ancestors.is_empty() {
            lines.push((t("It wasn't made from another song."), None));
        }
        for Ancestor { song, back } in &self.ancestors {
            let open = song.clip_id.clone().filter(|_| !song.deleted).map(|id| (id, song.title.clone()));
            lines.push((format!("{}: {}", plural(*back as i64, "{0} step back", "{0} steps back"), song.spoken_text()), open));
        }
        if self.cut {
            lines.push((t("It goes back further than Tin Pan looked."), None));
        }
        if self.children.is_empty() {
            lines.push((t("No songs made from it were found."), None));
        }
        lines.extend(self.children.iter().map(|c| (tf("Made from it: {0}", &[&c.display_title()]), Some((c.id.clone(), c.display_title())))));
        lines
    }
}

/// Walks the tree up from a song. `parents` answers with the songs one was made from.
fn walk(start: &str, mut parents: impl FnMut(&str) -> Result<Vec<CreditedSong>>) -> Result<(Vec<Ancestor>, bool)> {
    let mut found: Vec<Ancestor> = Vec::new();
    let mut seen: HashSet<String> = HashSet::from([start.to_string()]);
    let mut lookups = 1;
    // The songs still to read out, the next one last.
    let mut waiting: Vec<Ancestor> = parents(start)?.into_iter().rev().map(|song| Ancestor { song, back: 1 }).collect();
    let mut cut = false;
    while let Some(next) = waiting.pop() {
        let Some(id) = next.song.clip_id.clone() else {
            found.push(next);
            continue;
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let (back, deleted) = (next.back, next.song.deleted);
        found.push(next);
        if deleted {
            continue;
        }
        if lookups >= MOST_LOOKUPS {
            cut = true;
            continue;
        }
        lookups += 1;
        match parents(&id) {
            Ok(songs) => waiting.extend(songs.into_iter().rev().map(|song| Ancestor { song, back: back + 1 })),
            Err(e @ Error::SignInRequired(_)) => return Err(e),
            // Someone else's private song: the tree stops there, and the rest is still worth reading.
            Err(e) => log::warn!("Family tree: the songs {id} was made from didn't load: {e}"),
        }
    }
    Ok((found, cut))
}

impl SunoApi {
    /// A song's family tree. `known` are songs already loaded: the ones made from this song are its children,
    /// with the public covers and remixes Suno lists, which leave out your own private ones.
    pub fn family(&self, clip: &SunoClip, known: Vec<SunoClip>) -> Result<Family> {
        let (ancestors, cut) = walk(&clip.id, |id| self.credited_songs(id))?;
        let mut children: Vec<SunoClip> = known.into_iter().filter(|s| s.was_made_from(&clip.id)).collect();
        match self.remixes(&clip.id) {
            Ok(remixes) => children.extend(remixes),
            Err(e @ Error::SignInRequired(_)) => return Err(e),
            Err(e) => log::warn!("Family tree: the remixes didn't load: {e}"),
        }
        let mut seen = HashSet::from([clip.id.clone()]);
        children.retain(|c| seen.insert(c.id.clone()));
        Ok(Family { ancestors, children, cut })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn song(id: &str, how: &str) -> CreditedSong {
        CreditedSong { clip_id: Some(id.into()), title: id.to_uppercase(), creator: None, relationship: Some(how.into()), deleted: id == "gone" }
    }

    #[test]
    fn the_tree_reads_each_song_then_what_it_came_from_once() {
        // A mashup of two covers of one upload, one of which also credits a deleted song.
        let parents = |id: &str| Ok(match id {
            "mash" => vec![song("a", "MA"), song("b", "MA")],
            "a" => vec![song("root", "COV")],
            "b" => vec![song("root", "COV"), song("gone", "COV")],
            "gone" => panic!("a deleted song isn't looked up"),
            _ => vec![],
        });
        let (found, cut) = walk("mash", parents).unwrap();
        let read: Vec<(&str, usize)> = found.iter().map(|a| (a.song.clip_id.as_deref().unwrap(), a.back)).collect();
        assert_eq!((read, cut), (vec![("a", 1), ("root", 2), ("b", 1), ("gone", 2)], false));
        let lines = Family { ancestors: found, ..Family::default() }.lines();
        assert_eq!(lines[0], ("1 step back: A, mashup".into(), Some(("a".into(), "A".into()))));
        assert_eq!(lines[3], ("2 steps back: GONE, cover, deleted".into(), None));
        assert_eq!(lines.last().unwrap().0, "No songs made from it were found.");
    }

    #[test]
    fn a_long_chain_stops_a_failed_step_does_not_lose_the_rest_and_sign_in_does() {
        let (found, cut) = walk("0", |id| Ok(vec![song(&format!("{}", id.parse::<u32>().unwrap() + 1), "COV")])).unwrap();
        assert!(cut && found.len() == MOST_LOOKUPS);
        let private = |id: &str| if id == "x" { Ok(vec![song("y", "COV"), song("z", "SA")]) } else { Err(Error::api("private")) };
        assert_eq!(walk("x", private).unwrap().0.len(), 2);
        assert!(walk("x", |id| if id == "x" { Ok(vec![song("y", "COV")]) } else { Err(Error::SignInRequired("out".into())) }).is_err());
    }

    #[test]
    fn songs_know_what_they_were_made_from() {
        let made = |metadata| SunoClip::from_value(&json!({ "id": "child", "metadata": metadata })).unwrap();
        for metadata in [json!({ "cover_clip_id": "p" }), json!({ "mashup_clip_ids": ["q", "p"] }), json!({ "stem_from_id": "p" }), json!({ "concat_history": [{ "id": "p" }] }), json!({ "overpainting_clip_id": "p" })] {
            assert!(made(metadata.clone()).was_made_from("p"), "{metadata}");
        }
        assert!(!made(json!({ "cover_clip_id": "q" })).was_made_from("p"));
        assert_eq!(relation_words("??"), None);
    }
}

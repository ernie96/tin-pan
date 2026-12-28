//! Help with the words and the style while a form is open, as in the desktop's Create window and its
//! Extend, Cover and inspiration forms: Style boost, Style ideas, Write lyrics, Rewrite my lyrics, Back to my
//! words, Back to the original words and Suno's lyrics drafts.
//!
//! Their buttons are `stay` buttons: the form sends its values and its number (`form`), and stays open. What
//! comes back carries that number and goes into that form's boxes as a `fill` event (`fields` set, `if_empty` set only where the box is empty), or is
//! offered as a `choose` event: a title and lines, each with a `fill` or a `request` (with `ask` or
//! `confirm` as on a row's actions), sent with the form's values.

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::create::LyricsDraft;
use tinpan_core::i18n::{plural, t, tf};
use tinpan_net::{Command, FormId};

use crate::{State, plain, say};

/// The requests handled here.
pub const OPS: [&str; 13] =
    ["boost_style", "style_ideas", "write_lyrics", "lyrics_back", "cowrite", "original_words", "lyrics_drafts", "draft", "draft_text", "save_draft", "new_draft", "rename_draft", "delete_draft"];

/// A button that sends `request` with the form's values and leaves the form open.
pub fn button(label: &str, request: Value) -> Value {
    json!({ "kind": "button", "label": plain(t(label)), "request": request, "stay": true })
}

pub fn boost_button() -> Value {
    button("Style _boost", json!({ "op": "boost_style" }))
}

pub fn ideas_button() -> Value {
    button("Style i_deas...", json!({ "op": "style_ideas" }))
}

/// The number the app gave the form a request came from. What comes back carries it, and goes to that form.
pub fn form_of(request: &Value) -> FormId {
    request["form"].as_u64().and_then(|n| n.try_into().ok()).unwrap_or_default()
}

/// Boxes of an open form to set, and what to say about it.
pub fn fill(form: FormId, fields: Value, if_empty: Value, said: String) -> Value {
    json!({ "event": "fill", "form": form, "fields": fields, "if_empty": if_empty, "said": said })
}

/// Lines to pick one of, over an open form.
fn choose(form: FormId, title: String, choices: Vec<Value>) -> Value {
    json!({ "event": "choose", "form": form, "title": title, "choices": choices })
}

pub fn asked(op: &str, request: &Value, state: &mut State) -> Result<Value, Error> {
    let values = &request["values"];
    let raw = |id: &str| values[id].as_str().unwrap_or("").to_string();
    let text = |id: &str| raw(id).trim().to_string();
    let form = form_of(request);
    match op {
        "boost_style" => {
            let style = text("style");
            if style.is_empty() {
                return Err(Error::api(t("Type a style first, even a word or two.")));
            }
            let instrumental = values["instrumental"].as_bool().unwrap_or(false);
            let lyrics = Some(raw("lyrics")).filter(|words| !instrumental && !words.trim().is_empty());
            state.then.push(Command::BoostStyle { style, lyrics, instrumental, form });
            Ok(say(t("Boosting the style.")))
        }
        "style_ideas" => {
            state.then.push(Command::StyleIdeas { form });
            Ok(json!({}))
        }
        "write_lyrics" => {
            let topic = text("topic");
            if topic.is_empty() {
                return Err(Error::api(t("Type a topic first.")));
            }
            keep_words(form, &raw("lyrics"), state);
            state.then.push(Command::WriteLyrics { topic, form });
            Ok(say(t("Writing lyrics.")))
        }
        // Back to my words: the Lyrics box as it was before the last Write lyrics or Rewrite.
        "lyrics_back" => Ok(match state.words_before.remove(&form) {
            Some(words) => fill(form, json!({ "lyrics": words }), json!({}), t("Your words are back in the Lyrics box.")),
            None => say(t("There are no earlier words to go back to.")),
        }),
        "cowrite" => cowrite(request, state),
        "original_words" => match request["words"].as_str() {
            Some(words) => Ok(fill(form, json!({ "lyrics": words }), json!({}), t("The original words are back in the Lyrics box."))),
            None => Err(Error::api(t("The original words didn't load."))),
        },
        "lyrics_drafts" => {
            state.then.push(Command::LyricsDrafts { form });
            Ok(json!({}))
        }
        _ => draft_asked(op, request, state),
    }
}

/// What the Lyrics box held before new words replace it, for Back to my words; an empty box keeps what was
/// kept before, as the desktop's does.
fn keep_words(form: FormId, lyrics: &str, state: &mut State) {
    if !lyrics.trim().is_empty() {
        state.words_before.insert(form, lyrics.to_string());
    }
}

/// Change my lyrics: Suno changes the Lyrics box the way you ask, and the result replaces it. In Create
/// (`into` "create") Back to my words puts back what was there; in the Cover form (`into` "lyrics") Back to the
/// original words does.
fn cowrite(request: &Value, state: &mut State) -> Result<Value, Error> {
    let values = &request["values"];
    let into_lyrics = request["into"] == "lyrics";
    let raw = |id: &str| values[id].as_str().unwrap_or("").to_string();
    let lyrics = raw("lyrics");
    let instruction = raw(if into_lyrics { "change" } else { "cowrite" }).trim().to_string();
    if lyrics.trim().is_empty() {
        return Err(Error::api(if into_lyrics { t("Put lyrics in the Lyrics box first.") } else { t("Put lyrics in the Lyrics box first. Write lyrics makes some from a topic.") }));
    }
    if instruction.is_empty() {
        return Err(Error::api(if into_lyrics { t("Say how to change them in the How to change box first.") } else { t("Say what to change, for example: make the chorus rhyme.") }));
    }
    let form = form_of(request);
    if into_lyrics {
        state.cover_forms.insert(form);
    } else {
        keep_words(form, &lyrics, state);
    }
    state.then.push(Command::Cowrite { lyrics, instruction, title: raw("title"), style: raw("style"), form });
    Ok(say(t("Rewriting the lyrics.")))
}

pub fn boosted(style: &str, form: FormId) -> Value {
    fill(form, json!({ "style": style }), json!({}), tf("Style boosted: {0}", &[&style]))
}

pub fn ideas(ideas: &[String], form: FormId) -> Value {
    if ideas.is_empty() {
        return say(t("Suno has no style ideas right now."));
    }
    let choices = ideas.iter().map(|idea| json!({ "label": idea, "fill": fill(form, json!({ "style": idea }), json!({}), tf("Style: {0}", &[idea])) })).collect();
    choose(form, t("Style ideas. Pick one to put it in the Style box."), choices)
}

/// Written lyrics go straight into the Lyrics box; their title goes in Title when that's empty.
pub fn written(title: Option<String>, text: &str, form: FormId) -> Value {
    let title = title.map(|title| title.trim().to_string()).filter(|title| !title.is_empty());
    fill(form, json!({ "lyrics": text }), title.map_or_else(|| json!({}), |title| json!({ "title": title })), t("New lyrics are in the Lyrics box. Back to my words undoes it."))
}

/// The rewritten words replace the Lyrics box. In a Cover form, Back to the original words undoes it; in Create,
/// Back to my words does.
pub fn cowritten(text: &str, form: FormId, state: &State) -> Value {
    let said = if state.cover_forms.contains(&form) { t("New lyrics are in the Lyrics box. Back to the original words undoes it.") } else { t("New lyrics are in the Lyrics box. Back to my words undoes it.") };
    fill(form, json!({ "lyrics": text }), json!({}), said)
}

// ── Lyrics drafts ───────────────────────────────────────────────────

/// Drafts from Suno's lyrics editor. The first line saves the Lyrics box as a new draft; a draft offers
/// putting it in the Lyrics box, saving the Lyrics box into it, renaming and deleting.
pub fn drafts(drafts: Vec<LyricsDraft>, form: FormId, state: &mut State) -> Value {
    let title = if drafts.is_empty() {
        t("Lyrics drafts. You have none on Suno yet.")
    } else {
        plural(drafts.len() as i64, "Lyrics drafts. {0} draft; pick one for what to do with it.", "Lyrics drafts. {0} drafts; pick one for what to do with it.")
    };
    let mut choices = vec![json!({
        "label": plain(t("Save the Lyrics box as a new draft...")),
        "request": { "op": "new_draft" },
        "ask": { "field": "name", "title": t("Save as a new draft"), "ok": t("Save"), "from": "title" },
    })];
    choices.extend(drafts.iter().map(|draft| json!({ "label": draft.spoken_text(), "request": { "op": "draft", "id": draft.id } })));
    state.drafts = drafts;
    choose(form, title, choices)
}

fn draft_asked(op: &str, request: &Value, state: &mut State) -> Result<Value, Error> {
    let Some(draft) = state.drafts.iter().find(|draft| request["id"] == draft.id.as_str()).cloned() else {
        // A new draft has none yet; anything else asks about a draft that's no longer listed.
        return if op == "new_draft" { new_draft(request, state) } else { Err(Error::api(t("Something went wrong. Details are in the log."))) };
    };
    let lyrics = request["values"]["lyrics"].as_str().unwrap_or("").to_string();
    let name = draft.name();
    match op {
        "draft" => {
            let mut put = json!({ "label": t("Put it in the Lyrics box"), "request": { "op": "draft_text", "id": draft.id } });
            if !lyrics.trim().is_empty() {
                put["confirm"] = json!({ "text": t("Replace the lyrics in the Lyrics box?"), "ok": t("Put it in the Lyrics box") });
            }
            // Asked about only when there's something to save; an empty box is said at once.
            let mut save = json!({ "label": t("Save the Lyrics box into it"), "request": { "op": "save_draft", "id": draft.id } });
            if !lyrics.trim().is_empty() {
                save["confirm"] = json!({ "text": tf("Replace the words in the draft {0} with the Lyrics box?", &[&name]), "ok": t("Save") });
            }
            let choices = vec![
                put,
                save,
                json!({
                    "label": plain(t("Rename...")),
                    "request": { "op": "rename_draft", "id": draft.id },
                    "ask": { "field": "name", "title": tf("Rename {0}", &[&name]), "ok": t("Rename"), "value": draft.title },
                }),
                json!({
                    "label": plain(t("Delete...")),
                    "request": { "op": "delete_draft", "id": draft.id },
                    "confirm": { "text": tf("Delete the draft {0} from Suno? This can't be undone.", &[&name]), "ok": t("Delete draft") },
                }),
            ];
            return Ok(choose(form_of(request), draft.spoken_text(), choices));
        }
        "draft_text" => state.then.push(Command::DraftText { draft, form: form_of(request) }),
        "save_draft" => {
            if lyrics.trim().is_empty() {
                return Err(Error::api(t("The Lyrics box is empty, so there's nothing to save.")));
            }
            state.then.push(Command::SaveDraft { draft, lyrics });
        }
        "rename_draft" => {
            let title = request["name"].as_str().unwrap_or("").trim().to_string();
            if !title.is_empty() {
                state.then.push(Command::RenameDraft { draft, title });
            }
        }
        "delete_draft" => state.then.push(Command::DeleteDraft { draft }),
        _ => return new_draft(request, state),
    }
    Ok(json!({}))
}

fn new_draft(request: &Value, state: &mut State) -> Result<Value, Error> {
    let lyrics = request["values"]["lyrics"].as_str().unwrap_or("").to_string();
    if lyrics.trim().is_empty() {
        return Err(Error::api(t("The Lyrics box is empty, so there's nothing to save.")));
    }
    state.then.push(Command::NewDraft { title: request["name"].as_str().unwrap_or("").trim().to_string(), lyrics });
    Ok(json!({}))
}

/// A draft's words, into the Lyrics box; its title into Title when that's empty.
pub fn draft_text(draft: &LyricsDraft, text: Option<String>, form: FormId) -> Value {
    let Some(text) = text.filter(|text| !text.trim().is_empty()) else { return say(t("That draft has no lyrics yet.")) };
    let title = draft.title.trim();
    let if_empty = if title.is_empty() { json!({}) } else { json!({ "title": title }) };
    fill(form, json!({ "lyrics": text }), if_empty, tf("Lyrics from {0} are in the Lyrics box.", &[&draft.spoken_text()]))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn state() -> State {
        State::new(PathBuf::new(), PathBuf::new())
    }

    fn draft() -> LyricsDraft {
        LyricsDraft { id: "d1".into(), title: "Rain".into(), updated: None }
    }

    #[test]
    fn a_boost_needs_a_style_and_sends_the_words_only_when_there_are_some_to_sing() {
        let mut state = state();
        assert!(asked("boost_style", &json!({ "values": { "style": " " } }), &mut state).is_err());
        asked("boost_style", &json!({ "values": { "style": "folk", "lyrics": "La la", "instrumental": true } }), &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::BoostStyle { lyrics: None, instrumental: true, .. })));
        let boosted = boosted("folk, warm", 3);
        assert_eq!((&boosted["event"], &boosted["form"], &boosted["fields"]["style"]), (&json!("fill"), &json!(3), &json!("folk, warm")));
    }

    #[test]
    fn two_open_forms_each_get_their_own_answers_and_earlier_words() {
        let mut state = state();
        let ask = |form: u32, lyrics: &str| json!({ "op": "cowrite", "into": "create", "form": form, "values": { "lyrics": lyrics, "cowrite": "rhyme" } });
        asked("cowrite", &ask(1, "One"), &mut state).unwrap();
        asked("cowrite", &ask(2, "Two"), &mut state).unwrap();
        assert!(matches!(&state.then[..], [Command::Cowrite { form: 1, .. }, Command::Cowrite { form: 2, .. }]));
        assert_eq!(cowritten("Uno", 1, &state)["form"], 1);
        let back = |form: u32, state: &mut State| asked("lyrics_back", &json!({ "form": form, "values": {} }), state).unwrap();
        assert_eq!(back(1, &mut state)["fields"]["lyrics"], "One");
        assert_eq!(back(2, &mut state)["fields"]["lyrics"], "Two");
        assert_eq!(back(2, &mut state)["event"], "say", "once only");
        assert_eq!(ideas(&["folk".into()], 2)["form"], 2);
        assert_eq!(drafts(vec![draft()], 1, &mut state)["form"], 1);
        assert_eq!(asked("draft", &json!({ "id": "d1", "form": 1, "values": {} }), &mut state).unwrap()["form"], 1);
    }

    #[test]
    fn rewritten_lyrics_go_where_the_form_asked() {
        let mut state = state();
        let create = json!({ "op": "cowrite", "into": "create", "form": 1, "values": { "lyrics": "La la", "cowrite": "rhyme" } });
        asked("cowrite", &create, &mut state).unwrap();
        let cover = json!({ "op": "cowrite", "into": "lyrics", "form": 2, "values": { "lyrics": "La la", "cowrite": "rhyme" } });
        assert!(asked("cowrite", &cover, &mut state).is_err(), "the Cover form's box is How to change");
        let cover = json!({ "op": "cowrite", "into": "lyrics", "form": 2, "values": { "lyrics": "La la", "change": "rhyme" } });
        asked("cowrite", &cover, &mut state).unwrap();
        assert!(matches!(&state.then[..], [Command::Cowrite { form: 1, .. }, Command::Cowrite { form: 2, .. }]));
        let (in_create, in_cover) = (cowritten("Fa la", 1, &state), cowritten("Fa la", 2, &state));
        assert_eq!((&in_create["fields"]["lyrics"], &in_cover["fields"]["lyrics"]), (&json!("Fa la"), &json!("Fa la")));
        assert_ne!(in_create["said"], in_cover["said"], "each says how to undo it in that form");
        assert_eq!(asked("lyrics_back", &json!({ "form": 1, "values": {} }), &mut state).unwrap()["fields"]["lyrics"], "La la", "what the box held");
    }

    #[test]
    fn written_lyrics_bring_a_title_only_for_an_empty_title_box() {
        let written = written(Some(" Rain ".into()), "La la", 1);
        assert_eq!((&written["fields"]["lyrics"], &written["if_empty"]["title"]), (&json!("La la"), &json!("Rain")));
        assert_eq!(super::written(None, "La la", 1)["if_empty"], json!({}));
    }

    #[test]
    fn style_ideas_are_offered_to_pick_one() {
        let offered = ideas(&["folk".into(), "jazz".into()], 1);
        assert_eq!(offered["event"], "choose");
        assert_eq!(offered["choices"][1]["fill"]["fields"]["style"], "jazz");
        assert_eq!(ideas(&[], 1)["event"], "say");
    }

    #[test]
    fn a_draft_offers_what_can_be_done_with_it() {
        let mut state = state();
        let list = drafts(vec![draft()], 1, &mut state);
        assert_eq!(list["choices"].as_array().unwrap().len(), 2, "a new draft, then the one there is");
        let empty_box = asked("draft", &json!({ "id": "d1", "values": { "lyrics": "" } }), &mut state).unwrap();
        assert!(empty_box["choices"][0].get("confirm").is_none(), "nothing in the Lyrics box to replace");
        let actions = asked("draft", &json!({ "id": "d1", "values": { "lyrics": "La la" } }), &mut state).unwrap();
        assert_eq!(actions["choices"].as_array().unwrap().len(), 4);
        assert!(actions["choices"][0]["confirm"].is_object());
        assert!(asked("save_draft", &json!({ "id": "d1", "values": { "lyrics": " " } }), &mut state).is_err());
        asked("rename_draft", &json!({ "id": "d1", "name": "Snow", "values": {} }), &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::RenameDraft { title, .. }) if title == "Snow"));
        asked("new_draft", &json!({ "name": "New", "values": { "lyrics": "La" } }), &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::NewDraft { .. })));
        assert!(asked("delete_draft", &json!({ "id": "gone", "values": {} }), &mut state).is_err());
    }

    #[test]
    fn a_draft_with_words_fills_the_lyrics_box() {
        let filled = draft_text(&draft(), Some("La la".into()), 1);
        assert_eq!((&filled["fields"]["lyrics"], &filled["if_empty"]["title"]), (&json!("La la"), &json!("Rain")));
        assert_eq!(draft_text(&draft(), Some(" ".into()), 1)["event"], "say");
    }
}

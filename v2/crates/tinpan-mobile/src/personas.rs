//! The desktop's Library menu: Personas (yours, loved or followed: their songs, source song, love, rename,
//! public or private, trash), Custom models (train one from a playlist of 6 to 100 of your songs, rename,
//! archive) and Lyrics mashup. Each is a list, a form, or a line said.

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::create::SunoModel;
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::personas::{ModelBase, PendingModel, PersonaDetails, PersonaList};
use tinpan_net::{Command, FormId};

use crate::{State, plain, say, writing};

/// The requests handled here.
pub const OPS: [&str; 14] = [
    "personas",
    "persona_list",
    "persona_songs",
    "persona_source",
    "love_persona",
    "persona_edit_form",
    "persona_edit",
    "persona_visibility",
    "persona_trash",
    "custom_models",
    "model_bases",
    "train_model",
    "model_change",
    "mashup",
];

const LISTS: [(PersonaList, &str, &str); 3] = [(PersonaList::Mine, "mine", "My personas"), (PersonaList::Loved, "loved", "Personas I love"), (PersonaList::Followed, "followed", "Personas I follow")];

/// The desktop form's limits: a custom model's name, a persona's name.
const LONGEST_MODEL_NAME: usize = 16;
const LONGEST_PERSONA_NAME: usize = 80;

pub fn asked(op: &str, request: &Value, state: &mut State) -> Result<Value, Error> {
    let text = |name: &str| request[name].as_str().unwrap_or("").trim().to_string();
    let id = text("id");
    let name = text("name");
    // A change to a persona reads its list again afterwards, in place of the one showing.
    let changed = matches!(op, "love_persona" | "persona_edit" | "persona_visibility" | "persona_trash")
        .then(|| LISTS.iter().find(|(_, key, _)| *key == text("list")).map(|(list, _, _)| *list))
        .flatten();
    match op {
        "personas" => {
            let rows: Vec<Value> = LISTS.iter().map(|(_, key, label)| json!({ "id": "", "text": t(label), "open": { "op": "persona_list", "list": key } })).collect();
            return Ok(json!({ "event": "list", "title": plain(t("_Personas...")), "rows": rows }));
        }
        "persona_list" => {
            let list = LISTS.iter().find(|(_, key, _)| *key == text("list")).map_or(PersonaList::Mine, |(list, _, _)| *list);
            state.then.push(Command::PersonaList { list });
        }
        "persona_songs" => state.then.push(Command::PersonaSongs { id, name }),
        "persona_source" => state.then.push(Command::PersonaSource { clip_id: text("clip_id"), name }),
        "love_persona" => state.then.push(Command::LovePersona { id, name }),
        // Carried on from the form's Save, which has the persona's list.
        "persona_edit_form" => {
            let fields = json!([
                { "id": "name", "label": plain(t("_Name")), "kind": "text", "value": request["persona_name"] },
                { "id": "description", "label": plain(t("_Description (the voice and style, for example)")), "kind": "text", "value": request["description"] },
                { "kind": "button", "label": t("Save"), "request": { "op": "persona_edit", "id": id, "public": request["public"], "list": request["list"] } },
            ]);
            return Ok(json!({ "event": "form", "title": tf("Rename and describe {0}", &[&name]), "fields": fields }));
        }
        "persona_edit" => {
            let values = &request["values"];
            let new_name: String = values["name"].as_str().unwrap_or("").trim().chars().take(LONGEST_PERSONA_NAME).collect();
            if new_name.is_empty() {
                return Err(Error::api(t("Give the persona a name.")));
            }
            let description = values["description"].as_str().unwrap_or("").trim().to_string();
            let said = tf("Saved {0}.", &[&new_name]);
            state.then.push(Command::EditPersona { id, name: new_name, description, public: request["public"] == true, said });
        }
        "persona_visibility" => {
            let public = request["public"] == true;
            let said = if public { tf("{0} is private now.", &[&name]) } else { tf("{0} is public now.", &[&name]) };
            state.then.push(Command::EditPersona { id, name: text("persona_name"), description: text("description"), public: !public, said });
        }
        "persona_trash" => {
            let undo = request["trashed"] == true;
            let said = if undo { tf("Restored {0} from the trash.", &[&name]) } else { tf("Moved {0} to trash.", &[&name]) };
            state.then.push(Command::TrashPersona { id, undo, said });
        }
        "custom_models" => state.then.push(Command::PendingModels),
        // The playlists are read too, for the form to offer them.
        "model_bases" => state.then.extend([Command::Playlists { asked: false }, Command::ModelBases]),
        "train_model" => return train(request, state),
        "model_change" => {
            if request["change"] == "archive" {
                state.then.push(Command::ArchiveModel { id, said: tf("Archived {0}.", &[&name]) });
            } else {
                let new_name: String = text("new_name").chars().take(LONGEST_MODEL_NAME).collect();
                if new_name.is_empty() {
                    return Err(Error::api(t("Give the model a name.")));
                }
                state.then.push(Command::RenameModel { id, said: tf("Saved {0}.", &[&new_name]), name: new_name });
            }
            // The list is read again afterwards, in place of the one showing (the plan comes back first).
            state.refresh_models = true;
            state.then.push(Command::PendingModels);
        }
        _ => {
            let values = &request["values"];
            let (first, second) = (values["first"].as_str().unwrap_or("").trim().to_string(), values["second"].as_str().unwrap_or("").trim().to_string());
            if first.is_empty() || second.is_empty() {
                return Err(Error::api(t("Put lyrics in both boxes first.")));
            }
            state.then.push(Command::Mashup { first, second, form: writing::form_of(request) });
            return Ok(say(t("Mashing up the lyrics.")));
        }
    }
    // Only once the change has gone to Suno; Suno answers it before the list is read.
    if let Some(list) = changed {
        state.refresh_personas = Some(list);
        state.then.push(Command::PersonaList { list });
    }
    Ok(json!({}))
}

/// A persona list: each persona opens its songs; its actions are the rest of what the desktop offers. Read
/// again after a change, it takes the place of the one showing, even when it's empty now.
pub fn listed(list: PersonaList, personas: &[PersonaDetails], state: &mut State) -> Value {
    let refresh = state.refresh_personas.take() == Some(list);
    if personas.is_empty() && !refresh {
        return say(if list == PersonaList::Mine { t("You have no personas yet. Make a persona, under Make from it, makes one from a song.") } else { t("None yet.") });
    }
    let (_, key, label) = LISTS.iter().find(|(l, _, _)| *l == list).copied().unwrap_or(LISTS[0]);
    let rows: Vec<Value> = personas.iter().map(|p| persona_row(p, key)).collect();
    json!({ "event": "list", "title": t(label), "rows": rows, "refresh": refresh })
}

fn persona_row(p: &PersonaDetails, list: &str) -> Value {
    let name = p.display_name();
    let request = |op: &str| json!({ "op": op, "id": p.id, "name": name, "list": list });
    let action = |label: String, request: Value| json!({ "label": label, "request": request });
    let mut actions = Vec::new();
    if let Some(root) = &p.root_clip_id {
        let mut source = request("persona_source");
        source["clip_id"] = json!(root);
        actions.push(action(t("Its source song"), source));
    }
    actions.push(action(if p.is_loved { t("Stop loving it") } else { t("Love it") }, request("love_persona")));
    if p.is_owned {
        let mut edit = request("persona_edit_form");
        edit["persona_name"] = json!(p.name);
        edit["description"] = json!(p.description);
        edit["public"] = json!(p.is_public);
        actions.push(action(plain(t("Rename and describe...")), edit));
        let mut visibility = request("persona_visibility");
        visibility["persona_name"] = json!(p.name);
        visibility["description"] = json!(p.description);
        visibility["public"] = json!(p.is_public);
        actions.push(action(if p.is_public { t("Make it private") } else { t("Make it public") }, visibility));
        let mut trash = request("persona_trash");
        trash["trashed"] = json!(p.is_trashed);
        let mut trash = action(if p.is_trashed { t("Restore from the trash") } else { t("Move to the trash") }, trash);
        if !p.is_trashed {
            trash["confirm"] = json!({ "text": tf("Move the persona \"{0}\" to the trash?", &[&name]), "ok": t("Move to trash") });
        }
        actions.push(trash);
    }
    json!({ "id": "", "text": p.spoken_text(), "open": request("persona_songs"), "actions": actions })
}

/// Custom models: train a new one, the trained ones (rename, archive) and those still training. Read again
/// after a change, it takes the place of the one showing.
pub fn models(pending: &[PendingModel], state: &mut State) -> Value {
    let refresh = std::mem::take(&mut state.refresh_models);
    let ready: Vec<SunoModel> = state.billing.as_ref().map(|b| b.models.iter().filter(|m| m.is_custom()).cloned().collect()).unwrap_or_default();
    let mut rows = vec![json!({ "id": "", "text": plain(t("Train a new custom model from a playlist...")), "open": { "op": "model_bases" } })];
    rows.extend(ready.iter().filter_map(|model| {
        let id = model.id.clone()?;
        let name = model.display_name();
        let change = |change: &str| json!({ "op": "model_change", "change": change, "id": id, "name": name });
        Some(json!({
            "id": "",
            "text": name,
            "actions": [
                { "label": plain(t("Rename...")), "request": change("rename"), "ask": { "field": "new_name", "title": tf("Rename {0}", &[&name]), "ok": t("Save"), "value": model.name } },
                { "label": t("Archive it"), "request": change("archive"), "confirm": { "text": tf("Archive the custom model \"{0}\"? It leaves your model list.", &[&name]), "ok": t("Archive") } },
            ],
        }))
    }));
    let training = t("Suno is still training it; it shows up in the model list when it's ready.");
    rows.extend(pending.iter().map(|m| json!({ "id": "", "text": tf("{0}, still training", &[&m.name]), "open": { "op": "page", "title": m.name, "text": training } })));
    json!({ "event": "list", "title": plain(t("Custom mo_dels...")), "rows": rows, "refresh": refresh })
}

/// Train a custom model: a playlist of your songs, a name and the model it starts from.
pub fn train_form(bases: &[ModelBase], state: &State) -> Value {
    if state.playlists.is_empty() {
        return say(t("Put 6 to 100 of your songs in a playlist first; the model learns from them."));
    }
    let mut fields = vec![
        json!({ "id": "playlist", "label": plain(t("_Playlist with the songs to learn from")), "kind": "choice", "choices": state.playlists.iter().map(|p| p.spoken_text()).collect::<Vec<_>>(), "value": 0 }),
        json!({ "id": "name", "label": plain(t("_Name, up to 16 characters")), "kind": "text", "value": "" }),
    ];
    if !bases.is_empty() {
        fields.push(json!({ "id": "base", "label": plain(t("_Base model")), "kind": "choice", "choices": bases.iter().map(|b| b.name.clone()).collect::<Vec<_>>(), "value": bases.iter().position(|b| b.is_default).unwrap_or(0) }));
    }
    let request = json!({
        "op": "train_model",
        "playlists": state.playlists.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
        "bases": bases.iter().map(|b| b.key.clone()).collect::<Vec<_>>(),
    });
    fields.push(json!({ "kind": "button", "label": t("Train"), "request": request }));
    let intro = t("Suno learns your sound from the finished songs you made in a playlist (6 to 100 of them), and the new model joins your model list when it's trained. Your plan has to include custom models.");
    json!({ "event": "form", "title": t("Train a custom model"), "intro": intro, "fields": fields })
}

fn train(request: &Value, state: &mut State) -> Result<Value, Error> {
    let values = &request["values"];
    let name: String = values["name"].as_str().unwrap_or("").trim().chars().take(LONGEST_MODEL_NAME).collect();
    if name.is_empty() {
        return Err(Error::api(t("Give the model a name.")));
    }
    let chosen = |id: &str| values[id].as_u64().unwrap_or(0) as usize;
    let playlist_id = request["playlists"][chosen("playlist")].as_str().unwrap_or("").to_string();
    let base = request["bases"].get(chosen("base")).and_then(Value::as_str).map(str::to_string);
    // Suno takes a while: the playlist's songs are read first.
    let said = tf("Asking Suno to train {0}.", &[&name]);
    state.then.push(Command::TrainModel { playlist_id, name, base });
    Ok(say(said))
}

pub fn too_few(count: usize) -> Value {
    say(plural(count as i64, "That playlist has {0} finished song of yours; the model needs at least 6.", "That playlist has {0} finished songs of yours; the model needs at least 6."))
}

/// Lyrics mashup: a form that stays open; the result fills its Mashup box.
pub fn mashup_form() -> Value {
    let fields = json!([
        { "id": "first", "label": plain(t("_First lyrics")), "kind": "lines", "value": "" },
        { "id": "second", "label": plain(t("_Second lyrics")), "kind": "lines", "value": "" },
        { "kind": "button", "label": t("Mash up"), "request": { "op": "mashup" }, "stay": true },
        { "id": "mashup", "label": plain(t("_Mashup (copy it from here)")), "kind": "lines", "read_only": true, "value": "" },
    ]);
    let intro = t("Suno writes one set of lyrics from two. Paste or type both, then Mash up; the result appears in the Mashup box.");
    json!({ "event": "form", "title": t("Lyrics mashup"), "intro": intro, "fields": fields })
}

pub fn mashed(text: &str, form: FormId) -> Value {
    writing::fill(form, json!({ "mashup": text }), json!({}), t("The mashup is in the Mashup box."))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn persona(owned: bool, trashed: bool) -> PersonaDetails {
        PersonaDetails { id: "p1".into(), name: "Ana".into(), description: "warm".into(), is_public: false, is_loved: false, is_owned: owned, is_trashed: trashed, is_voice: false, root_clip_id: Some("c1".into()), creator: None }
    }

    #[test]
    fn your_own_persona_can_be_changed_and_others_only_loved() {
        let ops = |p: &PersonaDetails| persona_row(p, "mine")["actions"].as_array().unwrap().iter().map(|a| a["request"]["op"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(ops(&persona(false, false)), ["persona_source", "love_persona"]);
        let mine = persona_row(&persona(true, false), "mine");
        assert!(mine["actions"].as_array().unwrap().iter().any(|a| a["request"]["op"] == "persona_trash" && a["confirm"].is_object()), "trashing asks first");
        let trashed = persona_row(&persona(true, true), "mine");
        assert!(trashed["actions"].as_array().unwrap().iter().any(|a| a["request"]["op"] == "persona_trash" && a.get("confirm").is_none()), "restoring doesn't");
    }

    #[test]
    fn a_persona_edit_keeps_its_visibility_and_needs_a_name() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let form = asked("persona_edit_form", &persona_row(&persona(true, false), "loved")["actions"][2]["request"], &mut state).unwrap();
        let mut request = form["fields"][2]["request"].clone();
        request["values"] = json!({ "name": " ", "description": "" });
        assert!(asked("persona_edit", &request, &mut state).is_err());
        request["values"] = json!({ "name": "Bo", "description": "bright" });
        asked("persona_edit", &request, &mut state).unwrap();
        // The change, then the list it was changed in, read again in place of the one showing.
        assert!(matches!(&state.then[..], [Command::EditPersona { name, public: false, .. }, Command::PersonaList { list: PersonaList::Loved }] if name == "Bo"));
        assert_eq!(state.refresh_personas, Some(PersonaList::Loved));
        let again = listed(PersonaList::Loved, &[], &mut state);
        assert_eq!((&again["event"], &again["refresh"]), (&json!("list"), &json!(true)));
    }

    #[test]
    fn a_mashup_needs_both_lyrics_and_fills_its_box() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        assert!(asked("mashup", &json!({ "values": { "first": "La", "second": "" } }), &mut state).is_err());
        asked("mashup", &json!({ "form": 4, "values": { "first": "La", "second": "Da" } }), &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::Mashup { form: 4, .. })));
        let mashed = mashed("La da", 4);
        assert_eq!((&mashed["fields"]["mashup"], &mashed["form"]), (&json!("La da"), &json!(4)));
    }
}

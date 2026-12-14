//! The Library filters, as the desktop's (Alt+F): the workspace, disliked songs, each of Suno's own filters
//! and the order. Suno applies them itself, so paging and search follow them. The app keeps them between
//! runs: they come back from the `filters_saved` event and go in with `start`.

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::api::{FEED_FILTERS, Workspace};
use tinpan_core::config::LibraryConfig;
use tinpan_core::i18n::t;
use tinpan_core::library_filters::{DISLIKED, SORTS, choices, label, summary, value_of};

use crate::{State, plain};

/// The form, filled in with the filters as they are. The workspaces are the ones just read.
pub fn form(state: &State) -> Value {
    let library = &state.library;
    let mut spaces = vec![Workspace { id: String::new(), name: t("All workspaces"), songs: None }];
    spaces.extend(state.workspaces.iter().cloned());
    // A workspace chosen before (on another account, or since deleted) stays a choice, so the form says
    // what the library is filtered by and Apply doesn't drop it unasked.
    if !library.workspace_id.is_empty() && spaces.iter().all(|w| w.id != library.workspace_id) {
        spaces.push(Workspace { id: library.workspace_id.clone(), name: library.workspace_name.clone(), songs: None });
    }
    let choice = |id: &str, label: &str, choices: Vec<String>, at: usize| json!({ "id": id, "label": plain(t(label)), "kind": "choice", "choices": choices, "value": at });
    let mut fields = vec![
        choice("workspace", "_Workspace", spaces.iter().map(ToString::to_string).collect(), spaces.iter().position(|w| w.id == library.workspace_id).unwrap_or(0)),
        choice("disliked", "_Disliked songs", DISLIKED.iter().map(|(_, l)| t(l)).collect(), DISLIKED.iter().position(|(v, _)| *v == library.disliked).unwrap_or(0)),
    ];
    for (field, _, default) in FEED_FILTERS {
        let now = value_of(library, field, default);
        let options = choices(field);
        fields.push(choice(field, label(field), options.iter().map(|(_, l)| t(l)).collect(), options.iter().position(|(v, _)| *v == now).unwrap_or(0)));
    }
    fields.push(choice("sort", "_Order", SORTS.iter().map(|(_, l)| t(l)).collect(), SORTS.iter().position(|(id, _)| Some(*id) == library.sort.as_deref()).unwrap_or(0)));
    // The workspaces behind the list's lines go with the request, as they were when it opened.
    let workspaces: Vec<Value> = spaces.iter().map(|w| json!({ "id": w.id, "name": if w.id.is_empty() { String::new() } else { w.name.clone() } })).collect();
    fields.push(json!({ "kind": "button", "label": t("Apply"), "request": { "op": "filters", "workspaces": workspaces } }));
    let intro = t("Suno applies these filters itself, so paging and search follow them. Each one shows those songs, shows only them, or hides them.");
    json!({ "event": "form", "title": t("Library filters"), "intro": intro, "fields": fields })
}

/// The form came back: the filters change, and the app keeps them and reads the library again.
pub fn apply(request: &Value, state: &mut State) -> Result<Value, Error> {
    let values = &request["values"];
    let chosen = |id: &str| values[id].as_u64().unwrap_or(0) as usize;
    let mut library = state.library.clone();
    let workspace = &request["workspaces"][chosen("workspace")];
    library.workspace_id = workspace["id"].as_str().unwrap_or("").to_string();
    library.workspace_name = workspace["name"].as_str().unwrap_or("").to_string();
    library.disliked = DISLIKED[chosen("disliked").min(DISLIKED.len() - 1)].0.to_string();
    for (field, _, _) in FEED_FILTERS {
        let options = choices(field);
        library.show.insert(field.to_string(), options[chosen(field).min(options.len() - 1)].0.to_string());
    }
    library.sort = Some(SORTS[chosen("sort").min(SORTS.len() - 1)].0.to_string());
    let saved = serde_json::to_string(&library).map_err(|e| Error::api(e.to_string()))?;
    let said = summary(&library);
    state.library = library;
    // A search read with the old filters can't go on with them: its next page starts afresh.
    state.found.clear();
    Ok(json!({ "event": "filters_saved", "library_filters": saved, "said": said }))
}

/// The filters the app kept from an earlier run; ones it can't read are Suno's defaults.
pub fn kept(saved: &str) -> LibraryConfig {
    serde_json::from_str(saved).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn the_filters_chosen_are_kept_and_said() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        state.workspaces = vec![Workspace { id: "w1".into(), name: "Demos".into(), songs: None }];
        let form = form(&state);
        let fields = form["fields"].as_array().unwrap();
        assert_eq!(fields.len(), 2 + FEED_FILTERS.len() + 2, "workspace, disliked, Suno's filters, order, and Apply");
        assert!(fields.iter().all(|f| !f["label"].as_str().unwrap().contains('_')));
        let mut request = fields.last().unwrap()["request"].clone();
        request["values"] = json!({ "workspace": 1, "disliked": 2, "stem": 0, "sort": 1 });
        let saved = apply(&request, &mut state).unwrap();
        assert_eq!(saved["event"], "filters_saved");
        assert_eq!((state.library.workspace_id.as_str(), state.library.disliked.as_str(), state.library.sort.as_deref()), ("w1", "True", Some("oldest")));
        assert!(saved["said"].as_str().unwrap().starts_with("Demos"));
        assert_eq!(kept(saved["library_filters"].as_str().unwrap()), state.library, "the app gives them back as they were");
        assert_eq!(kept("not json"), LibraryConfig::default());
        let again = super::form(&state);
        assert_eq!((&again["fields"][0]["value"], &again["fields"][1]["value"]), (&json!(1), &json!(2)));
        // Signed in to another account, whose workspaces don't include it: it's still the one chosen.
        state.workspaces.clear();
        let elsewhere = super::form(&state);
        assert_eq!(elsewhere["fields"][0]["value"], 1);
        assert_eq!(elsewhere["fields"][0]["choices"][1], "Demos");
    }
}

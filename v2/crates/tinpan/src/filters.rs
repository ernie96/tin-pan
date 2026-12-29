//! The Library filters (Alt+F), as Tin Pan 1's: workspace, disliked songs, every filter Suno's own
//! library has, and the order. Suno applies them itself, so paging and search follow them. Kept in the
//! settings, which Tin Pan 1 shares.

use tinpan_core::api::{FEED_FILTERS, Workspace};
use tinpan_core::config::LibraryConfig;
use tinpan_core::i18n::t;
pub use tinpan_core::library_filters::summary;
use tinpan_core::library_filters::{DISLIKED, SORTS, choices, label, value_of};
use wxdragon::prelude::*;

use crate::form::{self, Field};

/// Shows the form; true when the filters changed and the library should load again.
pub fn edit(parent: &impl WxWidget, library: &mut LibraryConfig, workspaces: &[Workspace]) -> bool {
    let all = Workspace { id: String::new(), name: t("All workspaces"), songs: None };
    let mut spaces = vec![all];
    spaces.extend(workspaces.iter().cloned());
    let workspace_now = spaces.iter().position(|w| w.id == library.workspace_id).unwrap_or(0);

    let mut fields = vec![
        Field::choice("_Workspace", spaces.iter().map(ToString::to_string).collect(), workspace_now),
        Field::choice(
            "_Disliked songs",
            DISLIKED.iter().map(|(_, l)| t(l)).collect(),
            DISLIKED.iter().position(|(v, _)| *v == library.disliked).unwrap_or(0),
        ),
    ];
    for (field, _, default) in FEED_FILTERS {
        let now = value_of(library, field, default);
        let options = choices(field);
        fields.push(Field::choice(label(field), options.iter().map(|(_, l)| t(l)).collect(), options.iter().position(|(v, _)| *v == now).unwrap_or(0)));
    }
    fields.push(Field::choice("_Order", SORTS.iter().map(|(_, l)| t(l)).collect(), SORTS.iter().position(|(id, _)| Some(*id) == library.sort.as_deref()).unwrap_or(0)));

    let intro = t("Suno applies these filters itself, so paging and search follow them. Each one shows those songs, shows only them, or hides them.");
    let Some(fields) = form::show(parent, &t("Library filters"), &intro, &t("Apply"), fields, form::fine) else { return false };

    let chosen = &spaces[fields[0].selected()];
    library.workspace_id = chosen.id.clone();
    library.workspace_name = if chosen.id.is_empty() { String::new() } else { chosen.name.clone() };
    library.disliked = DISLIKED[fields[1].selected()].0.to_string();
    for (i, (field, _, _)) in FEED_FILTERS.iter().enumerate() {
        let value = choices(field)[fields[2 + i].selected()].0;
        library.show.insert((*field).to_string(), value.to_string());
    }
    library.sort = Some(SORTS[fields[2 + FEED_FILTERS.len()].selected()].0.to_string());
    true
}

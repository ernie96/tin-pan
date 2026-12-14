//! The Library filters' choices, as Tin Pan 1's: workspace, disliked songs, every filter Suno's own library
//! has, and the order. Suno applies them itself, so paging and search follow them. The desktop and the
//! phone apps show them in forms of their own.

use crate::api::{ANY, FEED_FILTERS, HIDE, ONLY};
use crate::config::LibraryConfig;
use crate::i18n::{t, tf};

pub const DISLIKED: [(&str, &str); 3] = [("False", "Hide songs I disliked"), ("Any", "Show songs I disliked too"), ("True", "Only songs I disliked")];
pub const SORTS: [(&str, &str); 4] = [("newest", "Newest first"), ("oldest", "Oldest first"), ("most-liked", "Most liked first"), ("least-liked", "Least liked first")];

/// The form label for each of Suno's filters, with its access key.
pub fn label(field: &str) -> &'static str {
    match field {
        "trashed" => "Songs in the _trash",
        "stem" => "_Stems",
        "fromStudioProject" => "Suno Stud_io songs",
        "liked" => "_Liked songs",
        "public" => "Pu_blic or private",
        "upload" => "_Uploaded songs",
        "cover" => "_Covers",
        "extend" => "_Extended songs",
        "remaster" => "_Remasters",
        "concat" => "W_hole songs (joined parts)",
        "persona" => "Songs with a _persona",
        "playlist" => "Songs in a pla_ylist",
        "unlocked" => "Downloaded be_fore",
        _ => "",
    }
}

/// A filter's three choices, in Suno's values: show both, only these, hide these.
pub fn choices(field: &str) -> [(&'static str, &'static str); 3] {
    if field == "public" {
        [(ANY, "Both"), (ONLY, "Only public"), (HIDE, "Only private")]
    } else {
        [(ANY, "Show"), (ONLY, "Only these"), (HIDE, "Hide")]
    }
}

pub fn value_of(library: &LibraryConfig, field: &str, default: &'static str) -> &'static str {
    let saved = library.show.get(field).map(String::as_str);
    [ANY, ONLY, HIDE].into_iter().find(|v| Some(*v) == saved).unwrap_or(default)
}

/// A short spoken description of the filters, for after they change: only what differs from Suno's defaults.
pub fn summary(library: &LibraryConfig) -> String {
    let mut parts = vec![if library.workspace_id.is_empty() { t("All workspaces") } else { library.workspace_name.clone() }];
    parts.push(match library.disliked.as_str() {
        "Any" => t("disliked shown"),
        "True" => t("only disliked"),
        _ => t("disliked hidden"),
    });
    for (field, _, default) in FEED_FILTERS {
        let value = value_of(library, field, default);
        if value == default {
            continue;
        }
        let shown = choices(field).iter().find(|(v, _)| *v == value).map(|(_, l)| t(l)).unwrap_or_default();
        parts.push(tf("{0}: {1}", &[&t(label(field)).replace('_', ""), &shown]));
    }
    parts.push(t(SORTS.iter().find(|(id, _)| Some(*id) == library.sort.as_deref()).map_or(SORTS[0].1, |(_, l)| l)));
    parts.join(", ") + "."
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_only_what_differs_from_sunos_defaults() {
        let mut library = LibraryConfig::default();
        assert_eq!(summary(&library), "All workspaces, disliked hidden, Newest first.");
        library.show.insert("stem".into(), "Any".into());
        library.show.insert("public".into(), "False".into());
        library.disliked = "True".into();
        library.sort = Some("oldest".into());
        assert_eq!(summary(&library), "All workspaces, only disliked, Stems: Show, Public or private: Only private, Oldest first.");
    }
}

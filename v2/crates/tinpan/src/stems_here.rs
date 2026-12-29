//! Song menu, Break into parts, Stems on this computer: Tin Pan splits a song itself, with no credits and no other
//! program. A form asks which stems and which format; they go in a folder of their own in the download folder.

use std::sync::Arc;

use tinpan_core::Error;
use tinpan_core::i18n::{t, tf};

use crate::form::{self, Field};
use crate::net::stems::{self, Going, Kind, StemJob};
use crate::net::{Command, Response};
use crate::{App, dialogs, speech};

/// The stems being made: the song's title, and how far they are.
pub struct MakingStems {
    title: String,
    going: Arc<Going>,
}

impl MakingStems {
    /// For the status bar.
    pub fn text(&self) -> String {
        let percent = self.going.percent();
        if self.going.is_fetching() { tf("Getting the stem model, {0}%", &[&percent]) } else { tf("Making stems, {0}%", &[&percent]) }
    }
}

/// What the form calls each way to split a song, with its download when that's still to come.
fn choice(kind: &Kind) -> String {
    let stems = match kind.stems.len() {
        2 => t("Vocals and instrumental"),
        _ => t("Vocals, bass, drums and other"),
    };
    if stems::is_here(kind) { stems } else { tf("{0} (downloads {1} MB the first time)", &[&stems, &megabytes(kind)]) }
}

fn megabytes(kind: &Kind) -> u64 {
    kind.model.size.div_ceil(1_000_000)
}

impl App {
    /// While a song's stems are being made, the same command stops them.
    pub(crate) fn stems_here(&mut self) {
        if let Some(making) = &self.making_stems {
            let question = tf("{0}. Stop making the stems of {1}?", &[&making.text(), &making.title]);
            if dialogs::confirm(&self.frame, &question, &t("Stems on this computer")) {
                making.going.stop();
                // It stops after the stretch of the song it's on.
                speech::say(&t("Stopping."));
            }
            return;
        }
        self.with_song_to_hear(|app, clip, file| {
            let last = &app.config.current.stems;
            let kind = stems::KINDS.iter().position(|kind| kind.name == last.model).unwrap_or(0);
            let format = stems::FORMATS.iter().position(|format| *format == last.format).unwrap_or(0);
            let title = clip.display_title();
            let intro = tf("Tin Pan splits {0} on this computer, without using credits. It can take as long as the song plays, or longer on an older computer. The stems go in a folder of their own in your download folder.", &[&title]);
            let fields = vec![
                Field::choice("_Stems", stems::KINDS.iter().map(choice).collect(), kind),
                Field::choice("Save _as", stems::FORMATS.map(String::from).to_vec(), format),
            ];
            let Some(fields) = form::show(&app.frame, &t("Stems on this computer"), &intro, &t("Make stems"), fields, form::fine) else { return };
            let (kind, format) = (&stems::KINDS[fields[0].selected()], stems::FORMATS[fields[1].selected()]);
            let Some(downloads) = app.download_folder() else { return };
            let last = &mut app.config.current.stems;
            (last.model, last.format) = (kind.name.to_string(), format.to_string());
            app.save_settings();
            speech::say(&if stems::is_here(kind) {
                tf("Making the stems of {0}.", &[&title])
            } else {
                tf("Getting the stem model, {0} MB. Then Tin Pan makes the stems of {1}.", &[&megabytes(kind), &title])
            });
            let going = Arc::new(Going::default());
            let folder = stems::stems_folder(&downloads, &clip, kind);
            app.making_stems = Some(MakingStems { title, going: going.clone() });
            app.net.send(Command::MakeStems(Box::new(StemJob { clip: Box::new(clip), file, kind, format, folder, going })));
        });
    }

    /// A song's stems are done, or were stopped.
    pub(crate) fn stems_made(&mut self, title: &str, made: Result<bool, Error>) {
        self.making_stems = None;
        match made {
            Ok(true) => speech::say(&tf("The stems of {0} are in your download folder.", &[&title])),
            Ok(false) => speech::say(&tf("Stopped making the stems of {0}.", &[&title])),
            Err(e) => self.respond(Response::Failed(e)),
        }
    }
}

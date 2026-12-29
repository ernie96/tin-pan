//! Song menu, Sharing, Upload to AnyAudio: a form with everything AnyAudio lets an upload say, then the song goes up and
//! its link is copied. The first time, it asks for an API key; the Settings tab sets another one or removes it.

use std::path::{Path, PathBuf};

use tinpan_core::anyaudio::{self, ApiKey, NewClip, Privacy, Question, Tags, parse_publish_date, publish_date_text};
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{t, tf};
use tinpan_core::{Error, secrets};
use wxdragon::prelude::*;

use crate::form::{self, Ask, Field, Problem, Tick, Value};
use crate::net::{AnyAudioUpload, Command, Response};
use crate::{App, speech};

impl App {
    /// The form needs AnyAudio's tags, so they're asked for first; `any_audio_form` goes on when they're here. Only the
    /// last song asked for gets its form, once.
    pub(crate) fn upload_to_any_audio(&mut self) {
        self.with_finished_song(|app, song| {
            if app.any_audio_key().is_some() || app.ask_for_any_audio_key() {
                app.any_audio_wanted = Some(song.id.clone());
                app.net.send(Command::AnyAudioTags { clip: Box::new(song) });
            }
        });
    }

    fn any_audio_key(&self) -> Option<ApiKey> {
        secrets::load_any_audio_key(&self.config.current.user)
    }

    /// Asks for the key and saves it; false when none was given.
    fn ask_for_any_audio_key(&mut self) -> bool {
        let fields = vec![Field::line("AnyAudio API _key", "", 0)];
        let intro = t("Tin Pan uploads to AnyAudio (anyaud.io) with an API key you make there. Sign in on their site, go to Services from your home page, then the API tab, and make a new key. When it asks for the scope, choose only audio.upload, then press Copy to clipboard and paste the key here. Tin Pan keeps it encrypted on this computer and sends it only to AnyAudio.");
        let is_key = |fields: &[Field]| if ApiKey::parse(&fields[0].text()).is_some() { Ok(()) } else { Err((0, t("That isn't an API key. Copy it from anyaud.io and paste it here."))) };
        let given = form::show(&self.frame, &t("AnyAudio API key"), &intro, &t("Save"), fields, is_key);
        let Some(key) = given.and_then(|fields| ApiKey::parse(&fields[0].text())) else { return false };
        if !secrets::save_any_audio_key(&mut self.config.current.user, &key) {
            speech::say_error(&t("The key couldn't be saved. Details are in the log."));
            return false;
        }
        self.save_settings();
        self.settings.show_any_audio_key(true);
        true
    }

    /// Settings, Set the AnyAudio API key.
    pub(crate) fn set_any_audio_key(&mut self) {
        if self.ask_for_any_audio_key() {
            speech::say(&t("AnyAudio API key saved."));
        }
    }

    /// Settings, Remove the AnyAudio API key.
    pub(crate) fn remove_any_audio_key(&mut self) {
        secrets::forget_any_audio_key(&mut self.config.current.user);
        self.save_settings();
        self.settings.show_any_audio_key(false);
        speech::say(&t("AnyAudio API key removed from Tin Pan. It still works until you delete it on anyaud.io."));
    }

    /// AnyAudio's tags came: the form opens, as it was left if AnyAudio didn't take this song before.
    pub(crate) fn any_audio_form(&mut self, clip: SunoClip, tags: Result<Tags, Error>) {
        if self.any_audio_wanted.as_deref() != Some(clip.id.as_str()) {
            return;
        }
        self.any_audio_wanted = None;
        let tags = match tags {
            Ok(tags) => tags,
            Err(e) => return self.respond(Response::Failed(e)),
        };
        if !tags.choices.iter().any(|tag| tag.is_ai_generated()) {
            log::warn!("AnyAudio has no AI generated tag now; nothing is ticked by itself");
        }
        let (details, file) = match self.any_audio_unsent.get(&clip.id) {
            Some(before) => (before.details.clone(), before.file.clone()),
            None => (NewClip::for_song(&clip.display_title(), &tags), None),
        };
        let fields = fields(&details, file.as_deref(), &tags);
        let intro = tf(
            "Uploads {0} to your AnyAudio account and copies its link. Only upload songs you have the right to share, and tick every tag that fits: AnyAudio's terms ask for honest tags. The description can use basic Markdown.",
            &[&clip.display_title()],
        );
        let its_tags = tags.clone();
        let filled = form::show(&self.frame, &t("Upload to AnyAudio"), &intro, &t("Upload"), fields.into(), move |fields| read(fields, &its_tags).map(|_| ()));
        let Some(Ok((details, file))) = filled.map(|fields| read(&fields, &tags)) else { return };
        let upload = AnyAudioUpload { clip, file, details };
        // Removed in Settings while the tags were on their way.
        let Some(key) = self.any_audio_key() else {
            self.keep_for_another_try(upload);
            speech::say_error(&t("There's no AnyAudio API key. Set one in Settings, under AnyAudio."));
            return;
        };
        speech::say(&tf("Uploading {0} to AnyAudio.", &[&upload.details.title]));
        self.any_audio_unsent.remove(&upload.clip.id);
        self.net.send(Command::UploadToAnyAudio { upload: Box::new(upload), key });
    }

    /// The song's form opens with this next time, except what costs credits: that's asked about again.
    fn keep_for_another_try(&mut self, upload: AnyAudioUpload) {
        let upload = AnyAudioUpload { details: upload.details.without_credits(), ..upload };
        self.any_audio_unsent.insert(upload.clip.id.clone(), upload);
    }

    /// The upload is over: its link is copied, or it's said why it didn't work and the form is kept for another try.
    pub(crate) fn any_audio_uploaded(&mut self, upload: AnyAudioUpload, link: Result<String, Error>) {
        let title = upload.details.title.clone();
        match link {
            Ok(link) if Clipboard::get().set_text(&link) => speech::say(&tf("Uploaded {0} to AnyAudio. Link copied.", &[&title])),
            Ok(link) => speech::say_error(&tf("Uploaded {0} to AnyAudio, but its link couldn't be copied. It's {1}", &[&title, &link])),
            Err(e) => {
                self.keep_for_another_try(upload);
                self.respond(Response::Failed(e));
            }
        }
    }
}

/// The form's fields, filled in from these details.
fn fields(details: &NewClip, file: Option<&Path>, tags: &Tags) -> [Field; 9] {
    let asks = |to: bool, (caption, question): Question| Some(Ask { to, caption, question });
    let tag_boxes = tags.choices.iter().map(|tag| Tick {
        ask: if tag.is_ai_generated() { asks(false, anyaudio::ai_tag_warning()) } else { None },
        ..Tick::new(tag.label(), details.tags.contains(&tag.id))
    });
    let mut paid = vec![Tick { ask: asks(true, anyaudio::premium_warning()), ..Tick::new(t("Use a premium clip credit, for a bigger file"), details.premium) }];
    if tags.promoted.is_some() {
        paid.push(Tick {
            ask: asks(true, anyaudio::promotion_warning()),
            ..Tick::new(t("Promote it, for a promotion credit now and one more each day"), details.promoted.is_some())
        });
    }
    [
        Field::line("_Title", &details.title, 0),
        Field::lines("_Description", &details.description, 0),
        Field::checks("Tags", tag_boxes.collect()),
        Field::choice("_Who can open it", Privacy::ALL.map(Privacy::label).to_vec(), Privacy::ALL.iter().position(|p| *p == details.privacy).unwrap_or(0)),
        Field::checks(
            "On its page",
            vec![
                Tick::new(t("Comments are allowed"), details.comments),
                Tick::new(t("Likes are allowed"), details.likes),
                Tick::new(t("Everyone sees how often it was played"), details.show_views),
                Tick::new(t("Everyone sees how often it was downloaded"), details.show_downloads),
            ],
        ),
        Field::new(
            "MP3 or FLAC _file to send (empty sends the song as an MP3)",
            Value::Path {
                value: file.map(|f| f.display().to_string()).unwrap_or_default(),
                files: Some(("MP3 or FLAC files", "*.mp3;*.flac")),
                button: "_Browse...",
                picker_title: "Choose the file to send to AnyAudio",
            },
        ),
        Field::line("Your own _codes for it, separated by commas (optional)", &details.identifiers, 0),
        Field::line("_Publish date, like 2026-12-31 18:00 (empty is now)", &publish_date_text(details.publish_at), 0),
        Field::checks("Paid options", paid),
    ]
}

/// What the form says, or which field something is missing from.
fn read(fields: &[Field], tags: &Tags) -> Result<(NewClip, Option<PathBuf>), Problem> {
    const FILE: usize = 5;
    const PUBLISH: usize = 7;
    let [title, description, tagged, who, page, file, codes, publish, paid] = fields else { unreachable!("the form has nine fields") };
    let details = NewClip {
        title: title.text(),
        description: description.text(),
        tags: tags.choices.iter().enumerate().filter(|(i, _)| tagged.ticked(*i)).map(|(_, tag)| tag.id).collect(),
        privacy: Privacy::ALL.get(who.selected()).copied().unwrap_or(Privacy::Unlisted),
        comments: page.ticked(0),
        likes: page.ticked(1),
        show_views: page.ticked(2),
        show_downloads: page.ticked(3),
        identifiers: codes.text(),
        publish_at: parse_publish_date(&publish.text()).map_err(|why| (PUBLISH, why))?,
        premium: paid.ticked(0),
        promoted: tags.promoted.filter(|_| paid.ticked(1)),
    };
    if let Some(missing) = details.whats_missing() {
        // The title, the description and the tags are what it needs, in the form's order.
        let at = [details.title.is_empty(), details.description.is_empty()].iter().position(|empty| *empty).unwrap_or(2);
        return Err((at, missing));
    }
    let file = Some(file.text()).filter(|path| !path.is_empty()).map(PathBuf::from);
    if file.as_deref().is_some_and(|path| !anyaudio::takes(path)) {
        return Err((FILE, t("Choose an MP3 or FLAC file that's on this computer, or leave the file empty.")));
    }
    Ok((details, file))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags() -> Tags {
        Tags::read(
            r#"{"tags":[
            {"description":"Content generated using AI tools","id":12,"name":"AI generated","system_only":false},
            {"description":"","id":7,"name":"R & B_music","system_only":false},
            {"description":"Promoted or marketed content","id":14,"name":"promoted","system_only":true}]}"#,
        )
        .unwrap()
    }

    fn described(tags: &Tags) -> NewClip {
        NewClip { description: "Made with Suno".into(), ..NewClip::for_song("Rain", tags) }
    }

    fn song_file() -> PathBuf {
        let file = std::env::temp_dir().join(format!("tinpan-anyaudio-form-{}.MP3", std::process::id()));
        std::fs::write(&file, "song").unwrap();
        file
    }

    fn boxes(field: &Field) -> &[Tick] {
        match &field.value {
            Value::Checks { boxes } => boxes,
            _ => panic!("not a group of boxes"),
        }
    }

    #[test]
    fn every_tag_has_a_box_and_only_ai_generated_starts_ticked() {
        let tags = tags();
        let fields = fields(&described(&tags), None, &tags);
        let shown: Vec<(&str, bool)> = boxes(&fields[2]).iter().map(|tick| (tick.label.as_str(), tick.value)).collect();
        assert_eq!(shown, [("AI generated (Content generated using AI tools)", true), ("R & B_music", false)]);
    }

    /// Taking the AI generated tag off warns; putting it back doesn't, nor does any other tag. What costs credits
    /// asks when it's ticked.
    #[test]
    fn the_boxes_that_matter_ask_first() {
        let tags = tags();
        let fields = fields(&described(&tags), None, &tags);
        let asks = |field: &Field| boxes(field).iter().map(|tick| tick.ask.as_ref().map(|ask| ask.to)).collect::<Vec<_>>();
        assert_eq!(asks(&fields[2]), [Some(false), None]);
        assert_eq!(asks(&fields[4]), [None; 4]);
        assert_eq!(asks(&fields[8]), [Some(true), Some(true)]);
        assert!(!fields[8].ticked(0) && !fields[8].ticked(1), "off until chosen");
        let warning = boxes(&fields[2])[0].ask.as_ref().unwrap();
        assert!(warning.question.contains("breaking those terms"));
    }

    #[test]
    fn everything_filled_in_is_read_back_the_same() {
        let (tags, file) = (tags(), song_file());
        let filled = NewClip {
            title: "Rain".into(),
            description: "Two\nlines".into(),
            tags: vec![7],
            privacy: Privacy::SignedIn,
            comments: true,
            likes: false,
            show_views: false,
            show_downloads: true,
            identifiers: "a-1, b-2".into(),
            publish_at: parse_publish_date("2020-01-02 03:04").unwrap(),
            premium: true,
            promoted: Some(14),
        };
        assert_eq!(read(&fields(&filled, Some(&file), &tags), &tags), Ok((filled, Some(file.clone()))));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn whats_missing_is_named() {
        let (tags, file) = (tags(), std::env::temp_dir());
        let good = described(&tags);
        for (details, file, at, problem) in [
            (NewClip { title: " ".into(), ..good.clone() }, None, 0, "AnyAudio needs a title."),
            (NewClip { description: String::new(), ..good.clone() }, None, 1, "AnyAudio needs a description. A few words are enough."),
            (NewClip { tags: Vec::new(), ..good.clone() }, None, 2, "AnyAudio needs at least one tag."),
            (good.clone(), Some(file.as_path()), 5, "Choose an MP3 or FLAC file that's on this computer, or leave the file empty."),
        ] {
            assert_eq!(read(&fields(&details, file, &tags), &tags).unwrap_err(), (at, problem.to_string()));
        }
        let mut wrong_date = fields(&good, None, &tags);
        wrong_date[7] = Field::line("_Publish date", "soon", 0);
        assert_eq!(read(&wrong_date, &tags).unwrap_err().0, 7, "the date's own box");
        assert!(read(&fields(&good, None, &tags), &tags).is_ok(), "with no file, the song itself goes");
    }
}

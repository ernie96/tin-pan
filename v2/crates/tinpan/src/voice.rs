//! Create menu, Make a voice from your singing: a voice persona from a recording of you singing, as Suno's
//! Create, Voice page makes one. Suno checks the voice is yours with a short phrase you record and choose
//! next; Tin Pan doesn't record, so both recordings are files made with any recorder.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tinpan_core::i18n::{t, tf};
use tinpan_core::voice::{Phrase, Singing};

use crate::form::{self, Field, Value};
use crate::net::{Command, VoiceDetails};
use crate::{App, speech};

const AUDIO: (&str, &str) = ("Audio files", "*.mp3;*.wav;*.m4a;*.flac;*.ogg;*.aac");

impl App {
    pub(crate) fn make_voice(&mut self) {
        if !self.signed_in_or_say() {
            return;
        }
        let fields = vec![
            Field::new("Recording of you _singing", Value::Path { value: String::new(), files: Some(AUDIO), button: "_Browse...", picker_title: "Choose a recording of you singing" }),
            Field::line("_Name", "", 100),
            Field::lines("_Description (optional)", "", 500),
            Field::line("S_tyles it suits (optional)", "", 300),
        ];
        let intro = t("Makes a voice persona that sings new songs in your voice. Choose a clear recording of you singing, without music, from about 30 seconds to a few minutes. Suno then asks you to record a short phrase to check the voice is yours. The voice stays private.");
        // The recording's length, found when it's checked and sent with it.
        let sung = Rc::new(Cell::new(0.0));
        let length_sung = sung.clone();
        let complete = move |fields: &[Field]| {
            let path = PathBuf::from(fields[0].text());
            if !path.is_file() {
                return Err((0, t("Choose the recording of you singing.")));
            }
            if fields[1].text().is_empty() {
                return Err((1, t("Give the voice a name.")));
            }
            let Some(Some(length)) = crate::uploads::length_of(&path) else {
                return Err((0, t("Tin Pan can't read that file as audio.")));
            };
            if length < 10.0 {
                return Err((0, t("That recording is too short. Sing for at least 10 seconds.")));
            }
            length_sung.set(length);
            Ok(())
        };
        let Some(fields) = form::show(&self.frame, &t("Make a voice from your singing"), &intro, &t("Next"), fields, complete) else { return };
        let details = VoiceDetails { name: fields[1].text(), description: fields[2].text(), styles: fields[3].text() };
        speech::say(&t("Sending your singing to Suno. This can take a minute."));
        self.net.send(Command::VoiceSinging { path: fields[0].text().into(), seconds: sung.get(), details: Box::new(details), language: tinpan_core::i18n::current().to_string() });
    }

    /// Suno has the singing and a phrase to check it with: the phrase recording is asked for.
    pub(crate) fn voice_phrase(&mut self, singing: Singing, phrase: Phrase, details: VoiceDetails, attempt: u8) {
        let recording = Value::Path { value: String::new(), files: Some(AUDIO), button: "_Browse...", picker_title: "Choose the recording of the phrase" };
        let fields = vec![Field::new("Recording of you saying the _phrase", recording)];
        let intro = tf("Suno checks the voice is yours. Record yourself saying this phrase in your own voice, in under 15 seconds, then choose the recording:\n\n{0}", &[&phrase.text]);
        let is_there = |fields: &[Field]| if Path::new(&fields[0].text()).is_file() { Ok(()) } else { Err((0, t("Choose the recording of the phrase."))) };
        let Some(fields) = form::show(&self.frame, &t("Check it's your voice"), &intro, &t("Check"), fields, is_there) else { return };
        speech::say(&t("Sending the phrase to Suno to check."));
        self.net.send(Command::VoiceCheck { singing: Box::new(singing), phrase: Box::new(phrase), path: fields[0].text().into(), details: Box::new(details), attempt });
    }
}

//! The sleep timer's choices and words, the same in every Tin Pan. The players do the rest.

use std::time::Duration;

use crate::i18n::{plural, t};

/// The times offered, in minutes.
const MINUTES: [u64; 9] = [5, 10, 15, 20, 30, 45, 60, 90, 120];

/// When the music stops by itself.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum When {
    Never,
    In(Duration),
    SongEnd,
}

/// What can be chosen, each with its line. Never and the song's end say when they're what's on now; a time running
/// down is said by `label`.
pub fn choices(now: When) -> Vec<(When, String)> {
    let line = |when: When, text: String| (when, if when == now { format!("{text}, {}", t("chosen")) } else { text });
    let mut lines = vec![line(When::Never, t("Off"))];
    lines.extend(MINUTES.map(|n| (When::In(Duration::from_secs(n * 60)), plural(n as i64, "In {0} minute", "In {0} minutes"))));
    lines.push(line(When::SongEnd, t("When this song ends")));
    lines
}

/// What the list is called, with the time left of one that's running down.
pub fn label(now: When) -> String {
    match now {
        When::In(left) => plural(minutes(left), "Pause the music ({0} minute left now)", "Pause the music ({0} minutes left now)"),
        _ => t("Pause the music"),
    }
}

/// What's said once one is chosen.
pub fn said(chosen: When) -> String {
    match chosen {
        When::Never => t("Sleep timer off."),
        When::In(time) => plural(minutes(time), "The music pauses in {0} minute.", "The music pauses in {0} minutes."),
        When::SongEnd => t("The music stops when this song ends."),
    }
}

/// A time in minutes, never fewer than are left.
fn minutes(time: Duration) -> i64 {
    time.as_secs().div_ceil(60) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_left_are_counted_up() {
        assert_eq!(minutes(Duration::from_secs(1800)), 30);
        assert_eq!(minutes(Duration::from_secs(1741)), 30);
        assert_eq!(minutes(Duration::from_secs(1)), 1);
    }

    #[test]
    fn what_is_on_now_is_said() {
        let chosen = |now: When| choices(now).into_iter().filter(|(_, line)| line.ends_with(", chosen")).map(|(when, _)| when).collect::<Vec<_>>();
        assert_eq!(chosen(When::Never), [When::Never]);
        assert_eq!(chosen(When::SongEnd), [When::SongEnd]);
        // 15 minutes left isn't the choice of 15 minutes made again.
        assert!(!label(When::Never).contains("15") && label(When::In(Duration::from_secs(900))).contains("15"));
    }
}

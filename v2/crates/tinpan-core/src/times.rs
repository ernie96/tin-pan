//! The times typed in forms: reading them, and checking the part of a song they pick out. Also how a form's other
//! numbers are written.

use crate::i18n::t;

/// 1.5 as "1.5" and 2.0 as "2".
pub fn trim_number(value: f64) -> String {
    format!("{value:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Suno makes a section of up to two minutes, as its Studio checks it.
const LONGEST_SECTION: f64 = 120.0;

/// Seconds, minutes:seconds or hours:minutes:seconds, as `format_time` writes them, with "." or "," before a
/// fraction. None when it isn't a time.
pub fn parse_time(typed: &str) -> Option<f64> {
    let parts: Vec<&str> = typed.split(':').collect();
    let (last, before) = parts.split_last()?;
    let seconds = last.trim().replace(',', ".").parse::<f64>().ok().filter(|s| s.is_finite() && *s >= 0.0)?;
    let whole: Vec<u32> = before.iter().map(|part| part.trim().parse().ok()).collect::<Option<_>>()?;
    match whole[..] {
        [] => Some(seconds),
        [minutes] if seconds < 60.0 => Some(f64::from(minutes) * 60.0 + seconds),
        [hours, minutes] if minutes < 60 && seconds < 60.0 => Some(f64::from(hours) * 3600.0 + f64::from(minutes) * 60.0 + seconds),
        _ => None,
    }
}

/// The part of a song between two boxes, either of which may be left empty. The error says what's wrong with it.
pub fn read_part(from: &str, to: &str) -> Result<(Option<f64>, Option<f64>), String> {
    let read = |typed: &str| if typed.trim().is_empty() { Ok(None) } else { parse_time(typed).map(Some).ok_or_else(|| t("Type the start and end as seconds, or minutes:seconds.")) };
    match (read(from)?, read(to)?) {
        (Some(start), Some(end)) if end <= start => Err(t("The end has to come after the start, inside the song.")),
        part => Ok(part),
    }
}

/// The section of a song to make again: both ends, inside the song (`length` is 0 when it isn't known) and no longer
/// than Suno makes.
pub fn read_section(from: &str, to: &str, length: f64) -> Result<(f64, f64), String> {
    let (Some(start), Some(end)) = read_part(from, to)? else { return Err(t("Type the start and end as seconds, or minutes:seconds.")) };
    if length > 0.0 && end > length + 0.5 {
        return Err(t("The end has to come after the start, inside the song."));
    }
    if end - start > LONGEST_SECTION {
        return Err(t("Suno replaces up to two minutes at a time."));
    }
    Ok((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::format_time;

    #[test]
    fn numbers_lose_the_zeros_they_dont_need() {
        assert_eq!((trim_number(2.50).as_str(), trim_number(2.0).as_str(), trim_number(10.0).as_str(), trim_number(0.0).as_str()), ("2.5", "2", "10", "0"));
    }

    #[test]
    fn times_are_seconds_or_minutes_and_seconds() {
        assert_eq!(parse_time("90"), Some(90.0));
        assert_eq!(parse_time(" 2:05 "), Some(125.0));
        assert_eq!(parse_time("1:02,5"), Some(62.5));
        for not_a_time in ["1:75", "x", "", "-3", "1:-5", ":", "1:60:00", "1:2:3:4", "inf", "NaN"] {
            assert_eq!(parse_time(not_a_time), None, "{not_a_time}");
        }
    }

    #[test]
    fn a_time_tin_pan_writes_reads_back() {
        for seconds in [0.0, 59.0, 60.0, 754.0, 3599.0, 3600.0, 3723.0] {
            assert_eq!(parse_time(&format_time(seconds)), Some(seconds));
        }
    }

    #[test]
    fn an_empty_end_is_allowed_and_a_mistyped_one_is_said() {
        assert_eq!(read_part("", " "), Ok((None, None)));
        assert_eq!(read_part("0:10", ""), Ok((Some(10.0), None)));
        assert_eq!(read_part("0:10", "0:20"), Ok((Some(10.0), Some(20.0))));
        assert!(read_part("0:10", "o:20").is_err(), "a slip of the finger isn't the same as leaving it empty");
        assert!(read_part("0:20", "0:20").is_err());
    }

    #[test]
    fn a_section_needs_both_ends_inside_the_song() {
        assert_eq!(read_section("0:30", "1:00", 200.0), Ok((30.0, 60.0)));
        assert_eq!(read_section("0:30", "1:00", 0.0), Ok((30.0, 60.0)), "a song whose length isn't known");
        assert!(read_section("0:30", "", 200.0).is_err());
        assert!(read_section("3:00", "3:30", 200.0).is_err());
        assert!(read_section("0:00", "2:05", 200.0).is_err());
    }
}

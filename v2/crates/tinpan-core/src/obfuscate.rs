//! Lyrics obfuscation for Suno: Unicode transformations to preserve lyric structure
//! and prevent automated content filter blocks.
//! Based on suno-lyrics-obfuscator (ProstoAndriuha, MIT).

use crate::i18n::t;

/// Obfuscation mode for lyrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ObfuscationMode {
    #[default]
    None,
    ZeroWidth,
    WordJoiner,
    SoftHyphen,
    Combined,
    Homoglyph,
}

impl ObfuscationMode {
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::ZeroWidth,
            2 => Self::WordJoiner,
            3 => Self::SoftHyphen,
            4 => Self::Combined,
            5 => Self::Homoglyph,
            _ => Self::None,
        }
    }
}

pub fn choices() -> Vec<String> {
    vec![
        t("None (original lyrics)"),
        t("Zero-width characters"),
        t("Word joiner"),
        t("Soft hyphens"),
        t("Combined (zero-width and soft hyphens)"),
        t("Cyrillic homoglyphs"),
    ]
}

const ZW_CHARS: [char; 3] = ['\u{200B}', '\u{200C}', '\u{200D}'];
const SOFT_HYPHEN: char = '\u{00AD}';
const WORD_JOINER: char = '\u{2060}';

/// Strips zero-width characters, soft hyphens and word joiners.
fn clean_special_characters(text: &str) -> String {
    text.chars()
        .filter(|&c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{00AD}' | '\u{2060}'))
        .collect()
}

/// A line that is one tag in round brackets, like (Chorus). "(Ooh) stay (ooh)" is sung words, not a tag.
fn is_round_tag(line: &str) -> bool {
    line.trim().strip_prefix('(').and_then(|rest| rest.strip_suffix(')')).is_some_and(|inside| !inside.contains(['(', ')']))
}

fn is_combining_mark(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '\'' || is_combining_mark(c)
}

fn split_graphemes(word: &str) -> Vec<String> {
    let mut clusters = Vec::new();
    let mut current = String::new();
    for c in word.chars() {
        if is_combining_mark(c) && !current.is_empty() {
            current.push(c);
        } else {
            if !current.is_empty() {
                clusters.push(current);
                current = String::new();
            }
            current.push(c);
        }
    }
    if !current.is_empty() {
        clusters.push(current);
    }
    clusters
}

fn homoglyph_for(c: char) -> char {
    match c {
        'a' => 'а',
        'c' => 'с',
        'e' => 'е',
        'i' => 'і',
        'j' => 'ј',
        'o' => 'о',
        'p' => 'р',
        's' => 'ѕ',
        'x' => 'х',
        'y' => 'у',
        'A' => 'А',
        'B' => 'В',
        'C' => 'С',
        'E' => 'Е',
        'H' => 'Н',
        'I' => 'І',
        'J' => 'Ј',
        'K' => 'К',
        'M' => 'М',
        'O' => 'О',
        'P' => 'Р',
        'T' => 'Т',
        'X' => 'Х',
        'Y' => 'У',
        other => other,
    }
}

fn obfuscate_word(word: &str, mode: ObfuscationMode) -> String {
    let letters = split_graphemes(word);
    if letters.len() <= 1 {
        return word.to_string();
    }

    match mode {
        ObfuscationMode::None => word.to_string(),
        ObfuscationMode::ZeroWidth => {
            let mut out = String::new();
            for (index, char_str) in letters.iter().enumerate() {
                out.push_str(char_str);
                if index < letters.len() - 1 {
                    out.push(ZW_CHARS[index % ZW_CHARS.len()]);
                }
            }
            out
        }
        ObfuscationMode::WordJoiner => {
            let mut out = String::new();
            for (index, char_str) in letters.iter().enumerate() {
                out.push_str(char_str);
                if index < letters.len() - 1 {
                    out.push(WORD_JOINER);
                }
            }
            out
        }
        ObfuscationMode::SoftHyphen => {
            let mut out = String::new();
            for (index, char_str) in letters.iter().enumerate() {
                out.push_str(char_str);
                if index < letters.len() - 1 && index % 2 == 0 {
                    out.push(SOFT_HYPHEN);
                }
            }
            out
        }
        ObfuscationMode::Combined => {
            let mut out = String::new();
            for (index, char_str) in letters.iter().enumerate() {
                out.push_str(char_str);
                if index < letters.len() - 1 {
                    out.push(ZW_CHARS[index % ZW_CHARS.len()]);
                    out.push(SOFT_HYPHEN);
                }
            }
            out
        }
        ObfuscationMode::Homoglyph => {
            let mut out = String::new();
            for char_str in &letters {
                for c in char_str.chars() {
                    out.push(homoglyph_for(c));
                }
            }
            out
        }
    }
}

/// Transforms lyrics according to the chosen obfuscation mode. Suno's own tags, `[Verse 1]` wherever they stand
/// and a line that is only `(Chorus)`, stay as they are, or Suno wouldn't know them.
pub fn obfuscate_lyrics(text: &str, mode: ObfuscationMode) -> String {
    if mode == ObfuscationMode::None || text.trim().is_empty() {
        return text.to_string();
    }
    clean_special_characters(text).lines().map(|line| obfuscate_line(line, mode)).collect::<Vec<_>>().join("\n")
}

fn obfuscate_line(line: &str, mode: ObfuscationMode) -> String {
    if is_round_tag(line) {
        return line.to_string();
    }
    let (mut out, mut rest) = (String::new(), line);
    while let Some(open) = rest.find('[')
        && let Some(length) = rest[open..].find(']')
    {
        let end = open + length + 1;
        out.push_str(&obfuscate_words(&rest[..open], mode));
        out.push_str(&rest[open..end]);
        rest = &rest[end..];
    }
    out + &obfuscate_words(rest, mode)
}

/// Each word of the text transformed, with what's between them as it was.
fn obfuscate_words(text: &str, mode: ObfuscationMode) -> String {
    let (mut out, mut word) = (String::new(), String::new());
    for c in text.chars() {
        if is_word_char(c) {
            word.push(c);
        } else {
            out.push_str(&obfuscate_word(&std::mem::take(&mut word), mode));
            out.push(c);
        }
    }
    out + &obfuscate_word(&word, mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_mode_returns_unmodified() {
        let input = "Hello world\n[Chorus]\nSing it loud!";
        assert_eq!(obfuscate_lyrics(input, ObfuscationMode::None), input);
    }

    #[test]
    fn a_tag_inside_a_line_stays_and_bracketed_words_change() {
        assert_eq!(obfuscate_lyrics("[Verse 1] Hi [soft] yo", ObfuscationMode::WordJoiner), "[Verse 1] H\u{2060}i [soft] y\u{2060}o");
        assert_eq!(obfuscate_lyrics("(ah) no (ah)", ObfuscationMode::WordJoiner), "(a\u{2060}h) n\u{2060}o (a\u{2060}h)");
        assert_eq!(obfuscate_lyrics("[hi", ObfuscationMode::WordJoiner), "[h\u{2060}i", "a bracket never closed is no tag");
    }

    #[test]
    fn preserves_structural_tags() {
        let input = "[Verse 1]\nHello world\n(Chorus)\nDon't stop";
        let out = obfuscate_lyrics(input, ObfuscationMode::ZeroWidth);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "[Verse 1]");
        assert!(lines[1].contains('\u{200B}'));
        assert_eq!(lines[2], "(Chorus)");
        assert!(lines[3].contains('\u{200B}'));
    }

    #[test]
    fn zero_width_steganography() {
        let input = "Sing";
        let out = obfuscate_lyrics(input, ObfuscationMode::ZeroWidth);
        assert_eq!(out, "S\u{200B}i\u{200C}n\u{200D}g");
    }

    #[test]
    fn word_joiner() {
        let input = "Sing";
        let out = obfuscate_lyrics(input, ObfuscationMode::WordJoiner);
        assert_eq!(out, "S\u{2060}i\u{2060}n\u{2060}g");
    }

    #[test]
    fn soft_hyphen() {
        let input = "Sing";
        let out = obfuscate_lyrics(input, ObfuscationMode::SoftHyphen);
        assert_eq!(out, "S\u{00AD}in\u{00AD}g");
    }

    #[test]
    fn combined_mode() {
        let input = "Sing";
        let out = obfuscate_lyrics(input, ObfuscationMode::Combined);
        assert_eq!(out, "S\u{200B}\u{00AD}i\u{200C}\u{00AD}n\u{200D}\u{00AD}g");
    }

    #[test]
    fn homoglyphs_cyrillic_swap() {
        let input = "Cats and dogs";
        let out = obfuscate_lyrics(input, ObfuscationMode::Homoglyph);
        assert!(out.contains('С')); // Cyrillic Es
        assert!(out.contains('а')); // Cyrillic a
        assert!(out.contains('о')); // Cyrillic o
        assert!(!out.contains('C')); // Latin C was swapped
    }

    #[test]
    fn cleans_prior_special_chars() {
        let dirty = "S\u{200B}i\u{2060}n\u{00AD}g";
        assert_eq!(clean_special_characters(dirty), "Sing");
    }
}

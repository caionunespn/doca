//! Doca's texts in each language. In the code they stay in Portuguese, and the Portuguese is each one's key in
//! `textos/*.txt`. What's missing in a language comes out in English.
use doca_types::Language;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;
use windows::Win32::Globalization::{GetUserDefaultLocaleName, GetUserDefaultUILanguage};

/// In the order they appear for choosing: the language, its name in itself, the tag and the texts.
const LANGUAGES: [(Language, &str, &str, &str); 8] = [
    (Language::Portuguese, "Português", "pt-BR", ""),
    (Language::English, "English", "en-US", include_str!("../texts/en.txt")),
    (Language::Spanish, "Español", "es-ES", include_str!("../texts/es.txt")),
    (Language::French, "Français", "fr-FR", include_str!("../texts/fr.txt")),
    (Language::German, "Deutsch", "de-DE", include_str!("../texts/de.txt")),
    (Language::Japanese, "日本語", "ja-JP", include_str!("../texts/ja.txt")),
    (Language::Chinese, "简体中文", "zh-CN", include_str!("../texts/zh.txt")),
    (Language::Korean, "한국어", "ko-KR", include_str!("../texts/ko.txt")),
];
const PORTUGUESE: usize = 0;
const ENGLISH: usize = 1;

/// The index in `LANGUAGES`. Until `set_value`, the code's Portuguese: tests don't depend on the Windows of whoever
/// runs them.
static CURRENT: AtomicU8 = AtomicU8::new(PORTUGUESE as u8);

/// What can be chosen, with the name to show. Following Windows comes first.
pub fn everything() -> Vec<(Language, &'static str)> {
    std::iter::once((Language::Windows, t("Do Windows"))).chain(LANGUAGES.iter().map(|l| (l.0, l.1))).collect()
}

/// Applies to everything painted from now on.
pub fn set_value(i: Language) {
    let n = LANGUAGES.iter().position(|l| l.0 == i).unwrap_or_else(of_windows_ui);
    CURRENT.store(n as u8, Ordering::Relaxed);
}

/// For the examples only: the one in `DOCA_LINGUA`, like `de-DE`.
#[doc(hidden)]
pub fn for_example() -> &'static str {
    let wants = std::env::var("DOCA_LINGUA").unwrap_or_default();
    set_value(LANGUAGES.iter().find(|l| l.2 == wants).map_or(Language::Portuguese, |l| l.0));
    tag()
}

/// The language tag, like `ja-JP`, for dates and for picking the right form of the ideograms.
pub fn tag() -> &'static str {
    LANGUAGES[current()].2
}

/// For writing dates: the person's region, with the formats they chose, if it's in the same language as Doca.
pub fn region() -> String {
    let mut b = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut b) }.max(1) as usize - 1;
    let hers = String::from_utf16_lossy(&b[..n]);
    if hers.get(..2) == tag().get(..2) {
        hers
    } else {
        tag().into()
    }
}

/// Whether decimals take a comma.
pub fn comma() -> bool {
    !["en", "ja", "zh", "ko"].contains(&&tag()[..2])
}

/// The text in the chosen language.
pub fn t(portuguese: &'static str) -> &'static str {
    at_place(current(), portuguese)
}

/// The text in each language, with its tag, for the tests that measure what has to fit.
#[doc(hidden)]
pub fn in_every_language(portuguese: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    LANGUAGES.iter().enumerate().map(move |(n, l)| (l.2, at_place(n, portuguese)))
}

/// Like `t`, with each `{}` replaced by one of the values, in order. In a translation, `{2}` is the second value, for
/// when the language needs another order.
pub fn tf(portuguese: &'static str, values_of: &[&dyn Display]) -> String {
    fills_in(t(portuguese), values_of)
}

fn fills_in(text: &str, values_of: &[&dyn Display]) -> String {
    let mut pieces = text.split('{');
    let mut s = String::from(pieces.next().unwrap_or_default());
    for (i, p) in pieces.enumerate() {
        let (which, rest) = p.split_once('}').unwrap_or(("", p));
        let i = which.parse().map_or(i, |n: usize| n - 1);
        s += &values_of.get(i).map(|v| v.to_string()).unwrap_or_default();
        s += rest;
    }
    s
}

fn current() -> usize {
    CURRENT.load(Ordering::Relaxed).into()
}

fn of_windows_ui() -> usize {
    of_language(unsafe { GetUserDefaultUILanguage() })
}

/// By the number Windows gives the language, ignoring the country.
fn of_language(id: u16) -> usize {
    let i = match id & 0x3ff {
        0x16 => return PORTUGUESE,
        0x0a => Language::Spanish,
        0x0c => Language::French,
        0x07 => Language::German,
        0x11 => Language::Japanese,
        0x04 => Language::Chinese,
        0x12 => Language::Korean,
        _ => return ENGLISH,
    };
    LANGUAGES.iter().position(|l| l.0 == i).unwrap_or(ENGLISH)
}

fn at_place(tongue: usize, portuguese: &'static str) -> &'static str {
    if tongue == PORTUGUESE {
        return portuguese;
    }
    let finds = |n: usize| table(n).get(portuguese).map(String::as_str);
    finds(tongue).or_else(|| finds(ENGLISH)).unwrap_or(portuguese)
}

fn table(tongue: usize) -> &'static HashMap<String, String> {
    static READ_ONES: [OnceLock<HashMap<String, String>>; LANGUAGES.len()] = [const { OnceLock::new() }; LANGUAGES.len()];
    READ_ONES[tongue].get_or_init(|| read(LANGUAGES[tongue].3))
}

/// A `> ` line with the Portuguese and, below it, the translation. `\n` is a line break.
fn read(file: &str) -> HashMap<String, String> {
    let breaks = |s: &str| s.trim_end().replace("\\n", "\n");
    let rows: Vec<&str> = file.lines().collect();
    rows.windows(2).filter_map(|l| Some((breaks(l[0].strip_prefix("> ")?), breaks(l[1])))).filter(|(_, v)| !v.is_empty()).collect()
}

/// The languages where this text is missing, or doesn't have the same `{}`. For the tests of code that keeps texts in
/// tables, which the test here doesn't see.
#[doc(hidden)]
pub fn missing(portuguese: &str) -> Vec<&'static str> {
    let slots = |s: &str| s.matches('{').count();
    let right_one = |n: usize| table(n).get(portuguese).is_some_and(|v| slots(v) == slots(portuguese));
    (ENGLISH..LANGUAGES.len()).filter(|n| !right_one(*n)).map(|n| LANGUAGES[n].2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The code of all the crates, without the tests.
    fn sources(p: &Path, joins: &mut Vec<String>) {
        for e in std::fs::read_dir(p).unwrap().flatten().map(|e| e.path()) {
            if e.is_dir() && !e.ends_with("target") {
                sources(&e, joins);
            } else if e.extension().is_some_and(|x| x == "rs") {
                let s = std::fs::read_to_string(&e).unwrap().replace('\r', "");
                joins.push(s.split("#[cfg(test)]\nmod tests").next().unwrap().into());
            }
        }
    }
    fn code_text() -> Vec<String> {
        let mut v = vec![];
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."), &mut v);
        v
    }
    /// What's between the quotes that open in `s`.
    fn literal(s: &str) -> Option<String> {
        let mut text = String::new();
        let mut letters = s.strip_prefix('"')?.chars();
        loop {
            match letters.next()? {
                '"' => return Some(text),
                '\\' => text.push(if let Some('n') = letters.next() { '\n' } else { '"' }),
                c => text.push(c),
            }
        }
    }

    /// All of its texts: it can be a choice, like `if x { "a" } else { "b" }`.
    fn in_first_argument(s: &str) -> Vec<String> {
        let (mut v, mut level, mut i) = (vec![], 0, 0);
        while let Some(c) = s[i..].chars().next() {
            match c {
                '"' => {
                    let end = s[i + 1..].match_indices('"').find(|(n, _)| !s[..i + 1 + n].ends_with('\\')).unwrap().0;
                    v.extend(literal(&s[i..]));
                    i += end + 1;
                }
                '(' | '{' | '[' => level += 1,
                ')' | '}' | ']' | ',' if level == 0 => break,
                ')' | '}' | ']' => level -= 1,
                _ => {}
            }
            i += c.len_utf8();
        }
        v
    }

    #[test]
    fn every_text_in_the_code_has_a_translation() {
        let mut remaining = vec![];
        for s in code_text() {
            for (i, _) in s.match_indices("t(").chain(s.match_indices("tf(")) {
                if s[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.') {
                    continue;
                }
                let inside = s[i..].split_once('(').unwrap().1.trim_start();
                for text in in_first_argument(inside) {
                    let at_place = missing(&text);
                    if !at_place.is_empty() {
                        remaining.push(format!("{text:?} em {at_place:?}"));
                    }
                }
            }
        }
        remaining.sort();
        remaining.dedup();
        assert!(remaining.is_empty(), "{} untranslated:\n{}", remaining.len(), remaining.join("\n"));
    }

    #[test]
    fn no_translation_is_left_over() {
        let all_things = code_text().join("\n");
        for (n, l) in LANGUAGES.iter().enumerate().skip(ENGLISH) {
            assert_eq!(table(n).len(), l.3.lines().filter(|l| l.starts_with("> ")).count(), "{}: a text repeated or untranslated", l.2);
            let only_in_this_one: Vec<_> = table(n).keys().filter(|k| !table(ENGLISH).contains_key(*k)).collect();
            assert!(only_in_this_one.is_empty(), "{}: {only_in_this_one:?}", l.2);
        }
        let left_overs: Vec<_> = table(ENGLISH).keys().filter(|k| !all_things.contains(&format!("\"{}\"", k.replace('"', "\\\"").replace('\n', "\\n")))).collect();
        assert!(left_overs.is_empty(), "{left_overs:?}");
    }

    #[test]
    fn follows_windows_and_falls_back_to_english() {
        // Brazil, Portugal, Mexico, Taiwan and Italy.
        assert_eq!([0x416, 0x816, 0x80a, 0x404, 0x410].map(|i| LANGUAGES[of_language(i)].2), ["pt-BR", "pt-BR", "es-ES", "zh-CN", "en-US"]);
        assert_eq!(at_place(ENGLISH, "isto não existe"), "isto não existe");
        assert_eq!(read("# nota\n> a\\nb\nc\\nd\n\n> vazio\n\n"), HashMap::from([("a\nb".to_string(), "c\nd".to_string())]));
        assert_eq!(fills_in("{} de {}", &[&"maio", &2026]), "maio de 2026");
        assert_eq!(fills_in("{2}年{1}", &[&"5月", &2026]), "2026年5月");
    }
}

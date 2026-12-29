//! Shows the launcher in another language. `Languages/<code>.json` has the English text on the
//! left. Every text passes through `ParentElement` below on its way to the screen, so the rest of
//! the code stays English. What has no translation stays English too.
//! shortcut: names for screen readers (`aria_label`) stay English, until someone asks for them.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use gpui::{AnyElement, IntoElement, SharedString, Text};

/// Setting value, own name, file. The first is what the launcher is written in.
pub const LANGUAGES: [(&str, &str, &str); 7] = [
    ("en", "English", ""),
    (
        "de",
        "Deutsch",
        include_str!("../../../../../Languages/de.json"),
    ),
    (
        "es",
        "Español",
        include_str!("../../../../../Languages/es.json"),
    ),
    (
        "fr",
        "Français",
        include_str!("../../../../../Languages/fr.json"),
    ),
    (
        "pt",
        "Português",
        include_str!("../../../../../Languages/pt.json"),
    ),
    (
        "ru",
        "Русский",
        include_str!("../../../../../Languages/ru.json"),
    ),
    (
        "zh-CN",
        "简体中文",
        include_str!("../../../../../Languages/zh-CN.json"),
    ),
];

thread_local! {
    static CURRENT: RefCell<(&'static str, Option<Translator>)> = const { RefCell::new(("en", None)) };
}

/// The place in `LANGUAGES` of what the settings say.
pub fn index_of(code: Option<&str>) -> usize {
    LANGUAGES
        .iter()
        .position(|(id, ..)| Some(*id) == code)
        .unwrap_or(0)
}

/// The language for a PC that is set to `locale`, such as "de-AT" or "pt_BR.UTF-8".
pub fn for_locale(locale: &str) -> Option<&'static str> {
    let locale = locale.replace('_', "-").to_lowercase();
    // Traditional Chinese is another script.
    if ["zh-tw", "zh-hk", "zh-mo", "zh-hant"]
        .iter()
        .any(|other| locale.starts_with(other))
    {
        return None;
    }
    let spoken = locale.split(['-', '.', '@']).next()?;
    LANGUAGES
        .iter()
        .map(|(id, ..)| *id)
        .find(|id| id.split('-').next() == Some(spoken))
}

/// Called for every frame; does nothing while the language stays the same.
pub fn select(code: Option<&str>) {
    let (id, _, file) = LANGUAGES[index_of(code)];
    CURRENT.with_borrow_mut(|current| {
        if current.0 != id {
            *current = (id, (!file.is_empty()).then(|| Translator::new(file)));
        }
    });
}

/// The text in the chosen language, for places that are not drawn by the launcher itself.
pub fn say(text: &str) -> String {
    translated(text).unwrap_or_else(|| text.to_owned())
}

fn translated(text: &str) -> Option<String> {
    let found = CURRENT.with_borrow_mut(|(_, translator)| translator.as_mut()?.translate(text));
    if vl_services::mac::ON_MAC {
        for_mac(found.as_deref().unwrap_or(text)).or(found)
    } else {
        found
    }
}

/// The texts are written for a PC. On a Mac they name the Mac and its Command key.
fn for_mac(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len() + 4);
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !c.is_alphanumeric())
            .unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        out.push_str(match word {
            "PC" => "Mac",
            "Ctrl" | "Strg" => "Cmd",
            word => word,
        });
        let gap = after.chars().next().map_or(0, char::len_utf8);
        out.push_str(&after[..gap]);
        rest = &after[gap..];
    }
    (out != text).then_some(out)
}

/// Text that is shown as it is: what the player types, and what ports, mods and people wrote.
pub fn as_is(text: impl Into<SharedString>) -> Text {
    Text::new_inaccessible(text.into())
}

fn in_language(child: impl IntoElement) -> AnyElement {
    let mut child = child.into_any_element();
    if !vl_services::mac::ON_MAC && CURRENT.with_borrow(|(_, translator)| translator.is_none()) {
        return child;
    }
    let text = child
        .downcast_mut::<SharedString>()
        .map(|text| text.clone())
        .or_else(|| {
            child
                .downcast_mut::<&'static str>()
                .map(|text| SharedString::from(*text))
        });
    match text.and_then(|text| translated(&text)) {
        Some(text) => SharedString::from(text).into_any_element(),
        None => child,
    }
}

/// Stands in for GPUI's trait of the same name: importing it by name hides the one in the prelude.
pub trait ParentElement: gpui::ParentElement + Sized {
    fn child(self, child: impl IntoElement) -> Self {
        gpui::ParentElement::child(self, in_language(child))
    }

    fn children(self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        gpui::ParentElement::children(self, children.into_iter().map(in_language))
    }
}

impl<T: gpui::ParentElement> ParentElement for T {}

/// A text with places for values, such as `Installing {}`.
struct Pattern {
    /// The fixed parts around the places; always one more than there are places.
    fixed: Vec<String>,
    places: Vec<String>,
    to: String,
    letters: usize,
    /// "{} port" next to "{} ports": the value is a number.
    counts: bool,
}

struct Translator {
    exact: HashMap<String, String>,
    /// The same without upper and lower case, for headings the code writes in capitals.
    any_case: HashMap<String, String>,
    patterns: Vec<Pattern>,
    known: HashMap<String, Option<String>>,
}

/// Splits at `{...}`: the parts between, and the places themselves.
fn split_places(text: &str) -> (Vec<String>, Vec<String>) {
    let (mut fixed, mut places) = (Vec::new(), Vec::new());
    let mut rest = text;
    while let Some(open) = rest.find('{')
        && let Some(length) = rest[open..].find('}')
    {
        fixed.push(rest[..open].to_owned());
        places.push(rest[open..=open + length].to_owned());
        rest = &rest[open + length + 1..];
    }
    fixed.push(rest.to_owned());
    (fixed, places)
}

impl Pattern {
    /// The values in the places, when the text fits.
    fn values<'a>(&self, text: &'a str) -> Option<Vec<&'a str>> {
        let last = self.fixed.len() - 1;
        let mut rest = text.strip_prefix(self.fixed[0].as_str())?;
        let mut values = Vec::with_capacity(last);
        for part in &self.fixed[1..last] {
            let at = rest.find(part.as_str())?;
            values.push(&rest[..at]);
            rest = &rest[at + part.len()..];
        }
        values.push(rest.strip_suffix(self.fixed[last].as_str())?);
        Some(values)
    }

    fn fill(&self, values: &[String]) -> String {
        let (fixed, places) = split_places(&self.to);
        let mut used = vec![false; values.len()];
        let mut out = fixed[0].clone();
        for (place, after) in places.iter().zip(&fixed[1..]) {
            // `{}` can be there more than once: they keep their order.
            let hit = (0..values.len()).find(|at| !used[*at] && self.places[*at] == *place);
            if let Some(at) = hit {
                used[at] = true;
                out.push_str(&values[at]);
            }
            out.push_str(after);
        }
        out
    }
}

impl Translator {
    fn new(file: &str) -> Self {
        let groups: BTreeMap<String, BTreeMap<String, String>> =
            serde_json::from_str(file).unwrap_or_default();
        let (mut exact, mut any_case) = (HashMap::new(), HashMap::new());
        let mut patterns = Vec::new();
        let texts: BTreeMap<String, String> = groups.into_values().flatten().collect();
        for (from, to) in &texts {
            if from == to {
                continue;
            }
            let counts = from.starts_with("{} ")
                && (texts.contains_key(&format!("{from}s"))
                    || from
                        .strip_suffix('s')
                        .is_some_and(|one| texts.contains_key(one)));
            let (from, to) = (from.trim().to_owned(), to.trim().to_owned());
            let (fixed, places) = split_places(&from);
            if places.is_empty() {
                any_case
                    .entry(from.to_lowercase())
                    .or_insert_with(|| to.clone());
                exact.entry(from).or_insert(to);
                continue;
            }
            let letters = fixed
                .iter()
                .flat_map(|part| part.chars())
                .filter(|ch| ch.is_ascii_alphabetic())
                .count();
            patterns.push(Pattern {
                fixed,
                places,
                to,
                letters,
                counts,
            });
        }
        // The one that says most wins: "Installing {}" before "{} {}".
        patterns.sort_by_key(|pattern| std::cmp::Reverse(pattern.letters));
        Self {
            exact,
            any_case,
            patterns,
            known: HashMap::new(),
        }
    }

    fn translate(&mut self, text: &str) -> Option<String> {
        if let Some(known) = self.known.get(text) {
            return known.clone();
        }
        let plain = text.trim();
        let found = self.find(plain, 0).map(|found| {
            let start = text.len() - text.trim_start().len();
            format!("{}{found}{}", &text[..start], &text[start + plain.len()..])
        });
        // Clocks and progress make new texts all the time.
        if self.known.len() > 20_000 {
            self.known.clear();
        }
        self.known.insert(text.to_owned(), found.clone());
        found
    }

    fn whole(&self, text: &str) -> Option<&String> {
        self.exact
            .get(text)
            .or_else(|| self.any_case.get(&text.to_lowercase()))
    }

    fn find(&self, text: &str, depth: usize) -> Option<String> {
        if let Some(whole) = self.whole(text) {
            return Some(whole.clone());
        }
        if depth > 5 || !text.chars().any(|ch| ch.is_ascii_alphabetic()) {
            return None;
        }
        // "{} is {}" fits half a page, so what says little comes after the split.
        let little = self
            .patterns
            .partition_point(|pattern| pattern.letters >= 6);
        self.fit(&self.patterns[..little], text, depth)
            .or_else(|| self.split(text, depth))
            .or_else(|| self.fit(&self.patterns[little..], text, depth))
            .or_else(|| Some(self.find(text.strip_suffix('.')?, depth + 1)? + "."))
    }

    fn fit(&self, patterns: &[Pattern], text: &str, depth: usize) -> Option<String> {
        for pattern in patterns {
            let Some(values) = pattern.values(text) else {
                continue;
            };
            if pattern.counts && !values[0].starts_with(|ch: char| ch.is_ascii_digit()) {
                continue;
            }
            let said: Vec<Option<String>> = values
                .iter()
                .map(|value| self.find(value, depth + 1))
                .collect();
            // "{} is {}" also fits ordinary sentences, such as what a mod says about itself.
            let sure = pattern.letters >= 6
                || said.iter().any(Option::is_some)
                || pattern.letters >= 2
                    && values
                        .iter()
                        .all(|value| value.split_whitespace().count() <= 3);
            if sure && pattern.letters > 0 {
                let values: Vec<String> = said
                    .into_iter()
                    .zip(values)
                    .zip(&pattern.fixed)
                    .map(|((said, value), before)| {
                        // The English plural, as in "3 port{}".
                        let plural = matches!(value, "s" | "es")
                            && before.ends_with(|ch: char| ch.is_ascii_alphabetic());
                        said.unwrap_or_else(|| if plural { "" } else { value }.to_owned())
                    })
                    .collect();
                return Some(pattern.fill(&values));
            }
        }
        None
    }

    /// Lines, sentences and lists, each part by itself.
    fn split(&self, text: &str, depth: usize) -> Option<String> {
        let mark = ["\n", "  ·  ", " · ", ". ", ", ", ": "]
            .into_iter()
            .find(|mark| text.contains(mark))?;
        let (keep, mark) = if mark == ". " { (".", " ") } else { ("", mark) };
        let parts: Vec<&str> = text.split(&format!("{keep}{mark}")).collect();
        let last = parts.len() - 1;
        let (mut out, mut any) = (String::new(), false);
        for (index, part) in parts.into_iter().enumerate() {
            let part = if index < last {
                format!("{part}{keep}")
            } else {
                part.to_owned()
            };
            let said = self.find(&part, depth + 1);
            any |= said.is_some();
            out.push_str(&said.unwrap_or(part));
            if index < last && !(mark == " " && out.ends_with('。')) {
                out.push_str(mark);
            }
        }
        any.then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_name_the_mac_and_its_keys() {
        let mac = |text: &str| for_mac(text);
        assert_eq!(mac("On this PC.").as_deref(), Some("On this Mac."));
        assert_eq!(
            mac("Find anything  ·  Ctrl K").as_deref(),
            Some("Find anything  ·  Cmd K")
        );
        assert_eq!(
            mac("Strg+K, für deinen PC").as_deref(),
            Some("Cmd+K, für deinen Mac")
        );
        assert_eq!(mac("PCI-Steckplatz, 电脑"), None);
    }

    #[test]
    fn the_language_of_the_pc_is_recognised() {
        for (locale, wanted) in [
            ("de-AT", Some("de")),
            ("pt_BR.UTF-8", Some("pt")),
            ("en-US", Some("en")),
            ("zh-CN", Some("zh-CN")),
            ("zh-TW", None),
            ("C.UTF-8", None),
            ("", None),
        ] {
            assert_eq!(for_locale(locale), wanted, "{locale}");
        }
    }

    #[test]
    fn texts_values_and_order() {
        let mut to = Translator::new(
            r#"{"a":{"Install":"安装","Installing {}":"正在安装 {}","{} of {name}, {}":"{name}：{}，{}",
                "{} is {}":"{} 是 {}","Ready":"就绪"," It is at {path}.":" 位于 {path}。",
                "{} port":"{} 个移植版","{} ports":"{} 个移植版","{} pack{}":"{} 个组件{}","{odd":"x"}}"#,
        );
        for (text, said) in [
            ("Install", Some("安装")),
            (" INSTALL ", Some(" 安装 ")),
            ("Installing VODKA", Some("正在安装 VODKA")),
            ("3 of Darner, 4", Some("Darner：3，4")),
            ("2 ports", Some("2 个移植版")),
            ("2 packs", Some("2 个组件")),
            ("I love this port", None),
            (
                "Installing 2 ports. It is at C:/a.",
                Some("正在安装 2 个移植版. 位于 C:/a。"),
            ),
            ("Ready · Install", Some("就绪 · 安装")),
            ("larp-more-better", None),
            ("A mod that is made to change the lights", None),
            ("", None),
            ("12:30", None),
        ] {
            assert_eq!(to.translate(text).as_deref(), said, "{text}");
            assert_eq!(to.translate(text).as_deref(), said, "{text} again");
        }
    }

    #[test]
    fn every_language_file_can_be_read() {
        for (id, _, file) in &LANGUAGES[1..] {
            let to = Translator::new(file);
            assert!(to.exact.len() > 1000 && to.patterns.len() > 300, "{id}");
        }
    }

    #[test]
    fn only_words_with_a_translation_change() {
        for (id, ..) in &LANGUAGES[1..] {
            select(Some(id));
            assert_ne!(say("Settings"), "Settings", "{id}");
            assert_eq!(say("larp-more-better"), "larp-more-better", "{id}");
        }
        // The English plural goes, also where the translation moved it behind the number.
        select(Some("de"));
        assert_eq!(
            say("Installed 2 of 3 selected packs."),
            "Installiert: 2 von 3."
        );
        select(Some("unknown"));
        assert_eq!(say("Settings"), "Settings");
    }
}

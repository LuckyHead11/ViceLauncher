//! Typing into a text field: the caret, the selection, and the keys people know from everywhere.
//! Every input of the launcher uses this.
// shortcut: the mouse only picks a field, it cannot select a part of the text. Add it when asked.

use gpui::{App, ClipboardItem, KeyDownEvent};

/// Where the caret is, counted in characters, and where a selection began.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextEdit {
    pub cursor: usize,
    anchor: Option<usize>,
}

/// What a field takes.
#[derive(Clone, Copy)]
pub struct Rules {
    pub multiline: bool,
    pub most: usize,
    pub takes: fn(char) -> bool,
}

/// One line of any text.
pub const LINE: Rules = Rules {
    multiline: false,
    most: usize::MAX,
    takes: |_| true,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed {
    /// The key means nothing to a text field.
    Nothing,
    Moved,
    Changed,
}

fn byte_at(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(byte, _)| byte)
}

/// The start of the word before `at`, or the end of the one after it.
fn word_edge(text: &str, at: usize, forward: bool) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let word = |index: usize| chars[index].is_alphanumeric() || chars[index] == '_';
    let mut at = at.min(chars.len());
    if forward {
        while at < chars.len() && !word(at) {
            at += 1;
        }
        while at < chars.len() && word(at) {
            at += 1;
        }
    } else {
        while at > 0 && !word(at - 1) {
            at -= 1;
        }
        while at > 0 && word(at - 1) {
            at -= 1;
        }
    }
    at
}

/// The same column one line up or down; the very start or end without such a line.
fn line_beside(text: &str, at: usize, down: bool) -> usize {
    let lines: Vec<usize> = text.split('\n').map(|line| line.chars().count()).collect();
    let (mut line, mut start) = (0, 0);
    while at > start + lines[line] {
        start += lines[line] + 1;
        line += 1;
    }
    let column = at - start;
    if down {
        match lines.get(line + 1) {
            Some(next) => start + lines[line] + 1 + column.min(*next),
            None => start + lines[line],
        }
    } else if line == 0 {
        0
    } else {
        start - lines[line - 1] - 1 + column.min(lines[line - 1])
    }
}

impl TextEdit {
    pub fn at_end(text: &str) -> Self {
        Self {
            cursor: text.chars().count(),
            anchor: None,
        }
    }

    /// The selected characters, from and to; both the same when nothing is selected.
    pub fn selection(&self) -> (usize, usize) {
        let anchor = self.anchor.unwrap_or(self.cursor);
        (anchor.min(self.cursor), anchor.max(self.cursor))
    }

    /// The same place in a text that is shown from another character on.
    pub fn shifted(&self, cursor: usize, length: usize) -> Self {
        Self {
            cursor,
            anchor: self
                .anchor
                .map(|anchor| (anchor + cursor).saturating_sub(self.cursor).min(length)),
        }
    }

    fn go(&mut self, to: usize, select: bool) {
        self.anchor = select.then(|| self.anchor.unwrap_or(self.cursor));
        self.cursor = to;
    }

    fn cut(&mut self, value: &mut String, from: usize, to: usize) {
        value.replace_range(byte_at(value, from)..byte_at(value, to), "");
        *self = Self {
            cursor: from,
            anchor: None,
        };
    }

    /// Puts text in place of the selection, as far as the field takes it.
    pub fn insert(&mut self, value: &mut String, text: &str, rules: Rules) {
        let (from, to) = self.selection();
        let left = rules
            .most
            .saturating_sub(value.chars().count().saturating_sub(to - from));
        let text: String = text
            .chars()
            .filter(|ch| !ch.is_control() || (rules.multiline && matches!(ch, '\n' | '\t')))
            .filter(|ch| (rules.takes)(*ch))
            .take(left)
            .collect();
        // A letter in a field for numbers must not delete what is selected.
        if text.is_empty() {
            return;
        }
        self.cut(value, from, to);
        value.insert_str(byte_at(value, from), &text);
        self.cursor = from + text.chars().count();
    }

    /// One key press. Enter, Tab and Escape are left to the caller.
    pub fn press(
        &mut self,
        value: &mut String,
        event: &KeyDownEvent,
        rules: Rules,
        cx: &mut App,
    ) -> Pressed {
        let mut copied = None;
        let paste = || cx.read_from_clipboard().and_then(|item| item.text());
        let pressed = self.apply(value, event, rules, paste, &mut copied);
        if let Some(text) = copied {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        pressed
    }

    fn apply(
        &mut self,
        value: &mut String,
        event: &KeyDownEvent,
        rules: Rules,
        paste: impl FnOnce() -> Option<String>,
        copied: &mut Option<String>,
    ) -> Pressed {
        let count = value.chars().count();
        // The text may have been changed from elsewhere, such as by a "Clear" button.
        self.cursor = self.cursor.min(count);
        self.anchor = self
            .anchor
            .map(|anchor| anchor.min(count))
            .filter(|anchor| *anchor != self.cursor);
        let before = value.clone();
        let key = event.keystroke.key.as_str();
        let modifiers = &event.keystroke.modifiers;
        // AltGr arrives as Ctrl+Alt and types a character.
        let alt_gr = modifiers.control && modifiers.alt && event.keystroke.key_char.is_some();
        let ctrl = super::app::shortcut_key(modifiers) && !alt_gr;
        let mac = vl_services::mac::ON_MAC;
        let by_word = if mac { modifiers.alt } else { ctrl };
        let shift = modifiers.shift;
        let (from, to) = self.selection();
        let selected = from != to;
        match key {
            "a" if ctrl => {
                self.anchor = (count > 0).then_some(0);
                self.cursor = count;
            }
            "c" | "x" if ctrl => {
                if selected {
                    let part = &value[byte_at(value, from)..byte_at(value, to)];
                    *copied = Some(part.to_owned());
                    if key == "x" {
                        self.cut(value, from, to);
                    }
                }
            }
            "v" if ctrl => {
                if let Some(text) = paste() {
                    self.insert(value, &text, rules);
                }
            }
            "backspace" | "delete" if selected => self.cut(value, from, to),
            "backspace" => {
                let start = if by_word {
                    word_edge(value, self.cursor, false)
                } else if ctrl {
                    0
                } else {
                    self.cursor.saturating_sub(1)
                };
                self.cut(value, start, self.cursor);
            }
            "delete" => {
                let end = if by_word {
                    word_edge(value, self.cursor, true)
                } else {
                    (self.cursor + 1).min(count)
                };
                self.cut(value, self.cursor, end);
            }
            "home" => self.go(0, shift),
            "end" => self.go(count, shift),
            "left" if mac && ctrl => self.go(0, shift),
            "right" if mac && ctrl => self.go(count, shift),
            "left" if by_word => self.go(word_edge(value, self.cursor, false), shift),
            "right" if by_word => self.go(word_edge(value, self.cursor, true), shift),
            // Without Shift, an arrow key goes to that end of the selection.
            "left" if selected && !shift => self.go(from, false),
            "right" if selected && !shift => self.go(to, false),
            "left" => self.go(self.cursor.saturating_sub(1), shift),
            "right" => self.go((self.cursor + 1).min(count), shift),
            "up" | "down" if rules.multiline => {
                self.go(line_beside(value, self.cursor, key == "down"), shift);
            }
            _ => {
                let typed = event
                    .keystroke
                    .key_char
                    .as_deref()
                    .or_else(|| (key == "space").then_some(" "))
                    .or_else(|| (key.chars().count() == 1).then_some(key));
                match typed {
                    Some(text)
                        if !ctrl
                            && (alt_gr || !super::app::alt_blocks(modifiers))
                            && !matches!(key, "enter" | "tab" | "escape") =>
                    {
                        self.insert(value, text, rules);
                    }
                    _ => return Pressed::Nothing,
                }
            }
        }
        if *value == before {
            Pressed::Moved
        } else {
            Pressed::Changed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;

    fn press(edit: &mut TextEdit, value: &mut String, keys: &str) {
        let mut clipboard = None;
        for key in keys.split(' ') {
            // The key for shortcuts on this system.
            let ctrl = if vl_services::mac::ON_MAC {
                "cmd-"
            } else {
                "ctrl-"
            };
            let event = KeyDownEvent {
                keystroke: Keystroke::parse(key.replace("mod-", ctrl).leak()).unwrap(),
                is_held: false,
                prefer_character_input: false,
            };
            let paste = clipboard.clone();
            edit.apply(value, &event, LINE, || paste, &mut clipboard);
        }
    }

    #[test]
    fn select_all_then_delete_type_or_cut() {
        for (keys, left) in [
            ("mod-a backspace", ""),
            ("mod-a delete", ""),
            ("mod-a x", "x"),
            ("mod-a left z", "zone two"),
            ("mod-a right z", "one twoz"),
            ("shift-left shift-left backspace", "one t"),
            ("home shift-right delete", "ne two"),
            ("mod-a mod-x mod-v mod-v", "one twoone two"),
            ("mod-a mod-c end mod-v", "one twoone two"),
        ] {
            let mut value = "one two".to_owned();
            let mut edit = TextEdit::at_end(&value);
            press(&mut edit, &mut value, keys);
            assert_eq!(value, left, "{keys}");
        }
    }

    #[test]
    fn a_text_cleared_from_elsewhere_is_no_problem() {
        let mut edit = TextEdit::at_end("a long text");
        let mut value = String::new();
        press(&mut edit, &mut value, "backspace a");
        assert_eq!(value, "a");
    }

    #[test]
    fn a_field_keeps_to_its_rules() {
        let digits = Rules {
            most: 4,
            takes: |ch| ch.is_ascii_digit(),
            ..LINE
        };
        let mut value = "60".to_owned();
        let mut edit = TextEdit {
            cursor: 2,
            anchor: Some(0),
        };
        edit.insert(&mut value, "x", digits);
        assert_eq!(value, "60");
        edit.insert(&mut value, "1a2345\n", digits);
        assert_eq!((value.as_str(), edit.cursor), ("1234", 4));
        let mut value = "\u{e9}\u{4e2d}".to_owned();
        let mut edit = TextEdit {
            cursor: 1,
            anchor: None,
        };
        edit.insert(&mut value, "\u{df}\nb", LINE);
        assert_eq!((value.as_str(), edit.cursor), ("\u{e9}\u{df}b\u{4e2d}", 3));
    }

    #[test]
    fn words_and_lines() {
        assert_eq!(word_edge("one, two", 8, false), 5);
        assert_eq!(word_edge("one, two", 5, false), 0);
        assert_eq!(word_edge("one, two", 3, true), 8);
        let text = "abcd\nx\n12345";
        assert_eq!(line_beside(text, 3, true), 6);
        assert_eq!(line_beside(text, 6, true), 8);
        assert_eq!(line_beside(text, 11, false), 6);
        assert_eq!(line_beside(text, 3, false), 0);
        assert_eq!(line_beside(text, 9, true), 12);
    }
}

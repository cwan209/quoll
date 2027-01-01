//! The notes a person writes on the diagrams of Quoll's chat (Luke 12/31), and the text they are sent
//! as: a line that says which diagram, then a numbered list, so that they read the same in the chat
//! and in Quoll's terminal.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::regions;
use crate::tf;
use crate::ui::language::english;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// The picture, as Quoll is told of it.
    pub about: String,
    /// The box or line in it.
    pub what: String,
    pub words: String,
}

/// Written and not sent yet, in the order they were. A note's number is its place here.
#[derive(Debug, Default)]
pub struct Notes {
    items: Vec<Note>,
}

impl Notes {
    #[must_use]
    pub fn items(&self) -> &[Note] {
        &self.items
    }

    /// The words of the note on this spot.
    #[must_use]
    pub fn on(&self, about: &str, what: &str) -> Option<&str> {
        let here = |n: &&Note| n.about == about && n.what == what;
        self.items.iter().find(here).map(|n| n.words.as_str())
    }

    /// Puts the note on its spot in place of the one there; one that says nothing takes it off.
    pub fn put(&mut self, note: Note) {
        let words = note.words.split_whitespace().collect::<Vec<_>>().join(" ");
        let note = Note { words, ..note };
        let here = |n: &Note| n.about == note.about && n.what == note.what;
        let at = self.items.iter().position(here);
        match (at, note.words.is_empty()) {
            (Some(i), false) => self.items[i] = note,
            (Some(i), true) => self.remove(i),
            (None, false) => self.items.push(note),
            (None, true) => {}
        }
    }

    pub fn remove(&mut self, i: usize) {
        if i < self.items.len() {
            self.items.remove(i);
        }
    }

    /// `text` with the notes on top, as it would be sent now.
    #[must_use]
    pub fn message(&self, text: &str) -> String {
        message(&self.items, text)
    }

    /// The picture files with notes, each with its notes' numbers and places.
    #[must_use]
    pub fn pictures(&self) -> Vec<(PathBuf, Vec<(usize, String)>)> {
        let mut all: Vec<(PathBuf, Vec<(usize, String)>)> = Vec::new();
        for (i, n) in self.items.iter().enumerate() {
            let Some(path) = regions::path_of(&n.about) else {
                continue;
            };
            let place = (i + 1, n.what.clone());
            match all.iter_mut().find(|(p, _)| p == Path::new(path)) {
                Some((_, places)) => places.push(place),
                None => all.push((path.into(), vec![place])),
            }
        }
        all
    }

    /// [`Self::message`], and the notes are gone.
    pub fn take(&mut self, text: &str) -> String {
        message(&std::mem::take(&mut self.items), text)
    }

    /// A message back in the box: its notes return here, the rest to the caller.
    pub fn put_back<'a>(&mut self, message: &'a str) -> &'a str {
        let (notes, rest) = split(message);
        let new = notes.into_iter().filter(|n| !self.items.contains(n));
        let new: Vec<Note> = new.collect();
        self.items.splice(0..0, new);
        rest
    }
}

/// Every language's: a message can come back to the box after a switch.
const HEADS: [(&str, &str); 2] = [("图上批注，", "："), ("Notes on the picture, ", ":")]; // lang: as-is

fn message(notes: &[Note], text: &str) -> String {
    let mut out = String::new();
    let mut about = None;
    for (i, n) in notes.iter().enumerate() {
        if about != Some(&n.about) {
            if about.is_some() {
                out.push('\n');
            }
            let (head, end) = HEADS[usize::from(english())];
            let _ = writeln!(out, "{head}{}{end}", n.about);
            about = Some(&n.about);
        }
        let line = tf!("**{}**：{}", "**{}**: {}", n.what, n.words);
        let _ = writeln!(out, "{}. {line}", i + 1);
    }
    if out.is_empty() {
        return text.to_owned();
    }
    if text.is_empty() {
        return out.trim_end().to_owned();
    }
    format!("{out}\n{text}")
}

/// The reverse of [`message`].
fn split(message: &str) -> (Vec<Note>, &str) {
    let mut notes = Vec::new();
    let mut rest = message;
    loop {
        let (block, after) = rest.split_once("\n\n").unwrap_or((rest, ""));
        let Some(mut found) = block_of(block) else {
            return (notes, rest);
        };
        notes.append(&mut found);
        rest = after;
    }
}

/// The pictures a sent message has notes on. A quote can stand before them.
#[must_use]
pub fn noted(message: &str) -> Vec<String> {
    let blocks = message.split("\n\n").filter_map(block_of);
    blocks
        .filter_map(|b| b.into_iter().next().map(|n| n.about))
        .collect()
}

fn block_of(block: &str) -> Option<Vec<Note>> {
    let (head, lines) = block.split_once('\n')?;
    let about = HEADS
        .iter()
        .find_map(|(start, end)| head.strip_prefix(start)?.strip_suffix(end))?;
    let one = |line: &str| {
        let (number, line) = line.split_once(". **")?;
        number.parse::<usize>().ok()?;
        let (what, words) = line.split_once("**")?;
        let words = words.strip_prefix('：').or(words.strip_prefix(": "))?;
        Some(Note {
            about: about.to_owned(),
            what: what.to_owned(),
            words: words.to_owned(),
        })
    };
    lines.lines().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(about: &str, what: &str, words: &str) -> Note {
        Note {
            about: about.into(),
            what: what.into(),
            words: words.into(),
        }
    }

    #[test]
    fn notes_go_on_top_of_the_words_and_come_back() {
        let mut n = Notes::default();
        assert_eq!(n.message("hi"), "hi");
        n.put(note(
            "流程图「借书」",
            "先还书",
            "不用先还：\n提醒 **一句**",
        ));
        n.put(note("流程图「借书」", "登记", "写上日期"));
        n.put(note("数据模型「书」", "书.名", "叫书名"));
        let sent = "图上批注，流程图「借书」：\n1. **先还书**：不用先还： 提醒 **一句**\n2. **登记**：写上日期\n\n图上批注，数据模型「书」：\n3. **书.名**：叫书名";
        assert_eq!(n.message(""), sent);
        let items = n.items().to_vec();
        for text in ["", "其他不变\n\n1. **a**：b"] {
            let whole = n.message(text);
            let mut back = Notes::default();
            assert_eq!(back.put_back(&whole), text);
            assert_eq!(back.items(), items);
            // They are still there when the page is built again.
            assert_eq!(back.put_back(&whole), text);
            assert_eq!(back.items(), items);
        }
        assert_eq!(n.take(""), sent);
        assert!(n.items().is_empty());
    }

    #[test]
    fn a_spot_has_one_note() {
        let mut n = Notes::default();
        n.put(note("a", "x", "one"));
        n.put(note("b", "x", "other"));
        n.put(note("a", "x", "two"));
        assert_eq!((n.on("a", "x"), n.items().len()), (Some("two"), 2));
        n.put(note("a", "x", "  "));
        assert_eq!((n.on("a", "x"), n.items().len()), (None, 1));
        n.put(note("a", "y", ""));
        assert_eq!(n.items().len(), 1);
    }

    #[test]
    fn what_a_person_typed_stays_their_words() {
        for typed in [
            "图上批注，我自己写的",
            "图上批注，a：\n随便",
            "1. **a**：b",
            "",
        ] {
            assert_eq!(split(typed), (Vec::new(), typed));
        }
    }
}

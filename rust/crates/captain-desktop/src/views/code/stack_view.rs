//! Every changed file on one page (Luke 12/31: the code page as GitHub's review of a pull request),
//! in one diff that scrolls through all of them. [`super::view::CodeView`] lists the files and
//! hands them in; this keeps the reader's place in them, what is unfolded, and their comments.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::diff::{
    DiffAnnotation, DiffEvent, DiffFile, DiffLinePosition, DiffMode, DiffParseOptions, DiffSide,
    DiffState,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, EventEmitter, Subscription};

use super::editor_line::{line_in_view, new_line_for_old, same_place};
use super::flipped;
use super::fold::{AROUND, first_shown, folded, hidden_runs};
use super::grammars::with_languages;
use super::notes::{Notes, diff_side, side};
use super::notes_view::NEW;
use super::picture::{self, Picture};
use super::review::Side;
use super::stack::{Item, key};
use crate::views::task::editor::first_changed_line;

#[path = "stack_draw.rs"]
mod draw;

/// Rows the pinned file header hides at the top.
const HIDDEN: u32 = 2;
/// Element id of the line over a file that may read differently from what runs.
const WARNING: &str = "flipped:";
/// And of the one over a file whose end is missing.
const CUT: &str = "cut:";

/// What the page asks of the view that holds it.
#[derive(Debug, Clone)]
pub enum Asks {
    /// The person scrolled to another file.
    At(String),
    /// Show this file alone: Markdown as a document, a patch as the diff it holds.
    Alone(String),
    /// A file too long to come with the others.
    Text(String),
}

/// The commented lines of a file already unfolded, and the text they are in.
type Seen = (Arc<str>, Vec<(Side, u32)>);

#[allow(missing_debug_implementations)] // holds entities
pub struct Stack {
    task: String,
    items: Rc<Vec<Item>>,
    state: Entity<DiffState>,
    notes: Entity<Notes>,
    marks: (u64, Vec<DiffAnnotation>),
    /// The files the person unfolded in full, by key.
    open: HashSet<String>,
    seen: HashMap<String, Seen>,
    /// The file last picked in the list: a short one at the end never gets to the top.
    picked: Option<String>,
    pictures: HashMap<String, Option<Picture>>,
    /// Long files asked for.
    asked: HashSet<String>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<Asks> for Stack {}

impl Stack {
    pub fn new(task: &str, notes: Entity<Notes>, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| {
            DiffState::new(Vec::new(), cx)
                .with_mode(DiffMode::Split)
                .with_context_lines(Some(AROUND))
        });
        let subs = vec![
            cx.observe(&notes, |_, _, cx| cx.notify()),
            cx.subscribe(&state, |this, _, ev: &DiffEvent, cx| {
                if matches!(ev, DiffEvent::Scrolled) {
                    this.picked = None;
                    if let Some(path) = this.at(cx).map(|i| i.file.path.clone()) {
                        cx.emit(Asks::At(path));
                    }
                }
            }),
        ];
        Self {
            task: task.to_owned(),
            items: Rc::default(),
            state,
            notes,
            marks: (0, Vec::new()),
            open: HashSet::new(),
            seen: HashMap::new(),
            picked: None,
            pictures: HashMap::new(),
            asked: HashSet::new(),
            _subs: subs,
        }
    }

    /// Another task: nothing of the last one's page is kept.
    pub fn set_task(&mut self, task: &str, cx: &mut Context<Self>) {
        task.clone_into(&mut self.task);
        self.open.clear();
        self.seen.clear();
        self.picked = None;
        self.pictures.clear();
        self.asked.clear();
        self.items = Rc::default();
        self.state.update(cx, |s, cx| s.set_files(Vec::new(), cx));
        cx.notify();
    }

    #[must_use]
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    fn item(&self, key: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.key() == key)
    }

    /// The files as they are now. Whoever is reading stays where they are.
    pub fn set(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        if *self.items == items {
            return;
        }
        let place = self.place(&items, cx);
        let files = items.iter().filter_map(file).collect::<Vec<_>>();
        self.items = Rc::new(items);
        let keys: HashSet<String> = self.items.iter().map(Item::key).collect();
        self.open.retain(|k| keys.contains(k));
        self.pictures.retain(|k, _| keys.contains(k));
        // The commented lines are folded again with everything else.
        self.seen.clear();
        self.marks.0 = u64::MAX;
        self.state.update(cx, |s, cx| {
            s.set_files(with_languages(files), cx);
        });
        self.reopen(cx);
        match place {
            Some(Place::Line(at)) => self.state.update(cx, |s, cx| s.scroll_to_line(at, cx)),
            Some(Place::File(k)) => self.state.update(cx, |s, cx| s.scroll_to_file(&k, cx)),
            None => {}
        }
        cx.notify();
    }

    /// Where the page has to stand once `next` is on it. `None`: at its top.
    fn place(&self, next: &[Item], cx: &App) -> Option<Place> {
        let top = self.state.read(cx).top_visible_line(DiffSide::Modified)?;
        let was = self.item(top.path())?;
        let first = self.items.first().map(Item::key);
        let line = u32::try_from(top.line()).ok()?;
        let old = was.text.as_ref()?;
        // The first line is at the top too when the person went past the cards over it.
        let at_start = line <= first_shown(old) && !self.past_cards(top.path(), cx);
        if at_start && first.as_deref() == Some(top.path().as_str()) {
            return None;
        }
        let k = was.key();
        let now = next.iter().find(|i| i.key() == k)?;
        if at_start {
            return Some(Place::File(k));
        }
        let to = same_place(old, now.text.as_ref()?, line, HIDDEN as usize)?;
        Some(Place::Line(DiffLinePosition::new(
            k,
            DiffSide::Modified,
            to as usize,
        )))
    }

    /// Comments stand under this file's bar, and not all of them are in sight.
    fn past_cards(&self, key: &str, cx: &App) -> bool {
        let seen = self.notes.read(cx).header_cards.borrow();
        self.marks
            .1
            .iter()
            .filter(|m| m.path().as_str() == key && m.position().is_none())
            .map(|m| m.id().to_string())
            .any(|id| !id.starts_with(CUT) && !id.starts_with(WARNING) && !seen.contains(&id))
    }

    /// The file whose row is marked in the list.
    #[must_use]
    pub fn here(&self, cx: &App) -> Option<String> {
        let item = self.at(cx).or_else(|| self.items.first())?;
        Some(item.file.path.clone())
    }

    /// The file at the top, or the one just picked.
    fn at(&self, cx: &App) -> Option<&Item> {
        if let Some(k) = &self.picked {
            return self.item(k);
        }
        let s = self.state.read(cx);
        let top = s
            .top_visible_line(DiffSide::Modified)
            .or_else(|| s.top_visible_line(DiffSide::Original))?;
        self.item(top.path())
    }

    /// The list's row was clicked.
    pub fn go(&mut self, path: &str, cx: &mut Context<Self>) {
        let k = key(&self.task, path);
        self.state.update(cx, |s, cx| {
            s.set_file_collapsed(&k, false, cx);
            s.scroll_to_file(&k, cx);
        });
        let long = self
            .item(&k)
            .is_some_and(|i| i.text.is_none() && !i.file.binary);
        if long && self.asked.insert(k.clone()) {
            cx.emit(Asks::Text(path.to_owned()));
        }
        self.picked = Some(k);
        cx.notify();
    }

    pub fn set_mode(&self, mode: DiffMode, cx: &mut App) {
        self.state.update(cx, |s, cx| s.set_mode(mode, cx));
    }

    /// Lines or words are selected: a new text would drop them.
    #[must_use]
    pub fn has_selection(&self, cx: &App) -> bool {
        let s = self.state.read(cx);
        s.selected_lines().is_some() || !s.selected_text(cx).is_empty()
    }

    /// The file and line the person's editor opens at: the selected line, else the top one.
    #[must_use]
    pub fn editor_target(&self, cx: &App) -> Option<(String, Option<u32>)> {
        let s = self.state.read(cx);
        let number = |n: usize| u32::try_from(n).ok();
        if let Some(r) = s.selected_lines() {
            let item = self.item(r.path())?;
            let n = number(r.start())?;
            let line = if r.side() == DiffSide::Modified {
                Some(n)
            } else {
                new_line_for_old(item.text.as_deref().unwrap_or_default(), n)
            };
            return Some((item.file.path.clone(), line));
        }
        let item = self.at(cx).or_else(|| self.items.first())?;
        let first = item.text.as_deref().and_then(first_changed_line);
        let top = s
            .top_visible_line(DiffSide::Modified)
            .filter(|t| t.path().as_str() == item.key())
            .and_then(|t| number(t.line()));
        let line = match (&item.text, top) {
            (Some(text), Some(top)) if top > first_shown(text) => {
                Some(line_in_view(text, top, HIDDEN, first))
            }
            _ => first,
        };
        Some((item.file.path.clone(), line))
    }

    /// A long file was asked for, and is here or did not come.
    pub fn answered(&mut self, path: &str, cx: &mut Context<Self>) {
        self.asked.remove(&key(&self.task, path));
        cx.notify();
    }

    // ---- folds ----

    /// All of one file, or only what is around its changes.
    fn unfold(&mut self, k: &str, cx: &mut Context<Self>) {
        if self.open.remove(k) {
            // The diff folds all files or none: the others are opened again.
            self.keeping_top(cx, |this, cx| {
                this.state.update(cx, DiffState::collapse_unchanged);
                this.seen.clear();
                this.reopen(cx);
                this.show_commented(cx);
            });
        } else {
            self.open.insert(k.to_owned());
            self.keeping_top(cx, |this, cx| this.open_folds(k, cx));
        }
        cx.notify();
    }

    fn reopen(&self, cx: &mut App) {
        for k in &self.open {
            self.open_folds(k, cx);
        }
    }

    /// Going to a line is the diff's only way to unfold one file, so [`Self::keeping_top`] goes
    /// back after it.
    fn open_folds(&self, k: &str, cx: &mut App) {
        let Some(text) = self.item(k).and_then(|i| i.text.clone()) else {
            return;
        };
        let runs = hidden_runs(&text);
        self.reveal(k, &runs, cx);
    }

    fn reveal(&self, k: &str, lines: &[(Side, u32)], cx: &mut App) {
        self.state.update(cx, |s, cx| {
            for (side, line) in lines {
                let at = DiffLinePosition::new(k.to_owned(), diff_side(*side), *line as usize);
                s.scroll_to_line(at, cx);
            }
        });
    }

    fn keeping_top(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        let top = self.state.read(cx).top_visible_line(DiffSide::Modified);
        f(self, cx);
        let Some(top) = top else {
            return;
        };
        let k = top.path().to_string();
        let text = self.item(&k).and_then(|i| i.text.clone());
        let start = text.map_or(0, |t| first_shown(&t) as usize);
        self.state.update(cx, |s, cx| {
            // A file still at its start: its first line would be under its own header.
            if top.line() <= start {
                s.scroll_to_file(&k, cx);
            } else {
                s.scroll_to_line(top, cx);
            }
        });
    }

    // ---- comments ----

    /// Every comment at its line, under the name its file has on this page.
    fn place_notes(&mut self, cx: &mut Context<Self>) {
        let notes = self.notes.read(cx);
        let v = notes.version();
        if self.marks.0 == v {
            return;
        }
        let mut out = Vec::new();
        for item in self.items.iter() {
            let k = item.key();
            let text = item.text.as_deref().unwrap_or_default();
            if flipped::in_patch(text).is_some() {
                out.push(DiffAnnotation::file(format!("{WARNING}{k}"), k.clone()));
            }
            if item.cut {
                out.push(DiffAnnotation::file(format!("{CUT}{k}"), k.clone()));
            }
            out.extend(notes.marks(&item.file.path, text, cx).into_iter().map(|m| {
                let id = m.id().clone();
                match m.position() {
                    Some(at) => DiffAnnotation::line(
                        id,
                        DiffLinePosition::new(k.clone(), at.side(), at.line()),
                    ),
                    None => DiffAnnotation::file(id, k.clone()),
                }
            }));
        }
        self.marks = (v, out);
        self.show_commented(cx);
    }

    /// Unfolds the lines that have a comment, once each: the person may fold them again.
    fn show_commented(&mut self, cx: &mut Context<Self>) {
        let mut hidden = Vec::new();
        for item in self.items.iter() {
            let k = item.key();
            let Some(text) = item.text.as_ref().filter(|_| !self.open.contains(&k)) else {
                continue;
            };
            let mut fresh = Vec::new();
            for m in self.marks.1.iter().filter(|m| m.path().as_str() == k) {
                let Some(at) = m.position() else { continue };
                let at = (
                    side(at.side()),
                    u32::try_from(at.line()).unwrap_or(u32::MAX),
                );
                let again = self.seen.contains_key(&k);
                let seen = self
                    .seen
                    .entry(k.clone())
                    .or_insert_with(|| (text.clone(), Vec::new()));
                if seen.1.contains(&at) {
                    continue;
                }
                seen.1.push(at);
                // Whoever writes there has the line in front of them, unless the text just changed.
                if !again || m.id().to_string() != NEW {
                    fresh.push(at);
                }
            }
            let lines = folded(text, &fresh);
            if !lines.is_empty() {
                hidden.push((k, lines));
            }
        }
        if !hidden.is_empty() {
            self.keeping_top(cx, |this, cx| {
                for (k, lines) in hidden {
                    this.reveal(&k, &lines, cx);
                }
            });
        }
    }

    /// Reads a changed picture the first time it is in sight.
    fn find_picture(&mut self, k: String, cx: &mut Context<Self>) {
        let Some(item) = self.item(&k) else { return };
        if self.pictures.contains_key(&k) {
            return;
        }
        let (task, path) = (item.task.clone(), item.file.path.clone());
        self.pictures.insert(k.clone(), None);
        picture::find(&task, &path, None, cx, move |this: &mut Self, found, _| {
            if this.item(&k).is_some() {
                this.pictures.insert(k, found);
            }
        });
    }
}

enum Place {
    Line(DiffLinePosition),
    File(String),
}

/// An item as the diff takes it. A patch it cannot read is a file without lines, which says so.
fn file(item: &Item) -> Option<DiffFile> {
    let options = DiffParseOptions::new().truncated_hunks(item.cut);
    let read = |text: &str| {
        let files = DiffFile::parse_with(text, options).ok()?;
        files.into_iter().next()
    };
    read(&item.diff()).or_else(|| read(&item.name_only()))
}

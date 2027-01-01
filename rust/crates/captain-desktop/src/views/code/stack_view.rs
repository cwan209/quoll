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
use super::ticks::Tick;
use crate::views::task::editor::first_changed_line;

#[path = "stack_draw.rs"]
mod draw;
#[path = "stack_look.rs"]
mod look;
#[path = "stack_seen.rs"]
mod seen;

/// Rows the pinned file header hides at the top.
const HIDDEN: u32 = 2;
/// Element id of the line over a file that may read differently from what runs.
const WARNING: &str = "flipped:";
/// And of the one over a file whose end is missing.
const CUT: &str = "cut:";
/// Between the task a comment is on and the comment's own id.
const OF: &str = "|";

/// What the page asks of the view that holds it.
#[derive(Debug, Clone)]
pub enum Asks {
    /// The person scrolled to another file, of this task.
    At(String, String),
    /// Show this file alone: Markdown as a document, a patch as the diff it holds.
    Alone(String),
    /// A file too long to come with the others.
    Text(String, String),
}

/// The commented lines of a file already unfolded, and the text they are in.
type Seen = (Arc<str>, Vec<(Side, u32)>);

#[allow(missing_debug_implementations)] // holds entities
pub struct Stack {
    task: String,
    items: Rc<Vec<Item>>,
    /// The same with the files of the sections that are folded.
    given: Vec<Item>,
    /// The tasks whose sections are folded.
    folded: HashSet<String>,
    /// And those whose boilerplate is not.
    unrolled: HashSet<String>,
    state: Entity<DiffState>,
    /// The comments on the main task, and those on its subtasks: they go to who wrote the code.
    notes: Entity<Notes>,
    others: HashMap<String, (Entity<Notes>, Subscription)>,
    marks: (u64, Vec<DiffAnnotation>),
    /// The files the person unfolded in full, by key.
    open: HashSet<String>,
    seen: HashMap<String, Seen>,
    /// The file last picked in the list: a short one at the end never gets to the top.
    picked: Option<String>,
    pictures: HashMap<String, Option<Picture>>,
    /// How the person stands to each file, by key.
    ticks: HashMap<String, Tick>,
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
            cx.subscribe(&state, |this, _, ev: &DiffEvent, cx| match ev {
                DiffEvent::Scrolled => {
                    this.picked = None;
                    if let Some(i) = this.at(cx) {
                        cx.emit(Asks::At(i.task.clone(), i.file.path.clone()));
                    }
                }
                DiffEvent::FileCollapsed(k) => this.fold_section(k, true, cx),
                DiffEvent::FileExpanded(k) => this.fold_section(k, false, cx),
                _ => {}
            }),
        ];
        Self {
            task: task.to_owned(),
            items: Rc::default(),
            given: Vec::new(),
            folded: HashSet::new(),
            unrolled: HashSet::new(),
            state,
            notes,
            others: HashMap::new(),
            marks: (0, Vec::new()),
            open: HashSet::new(),
            seen: HashMap::new(),
            picked: None,
            pictures: HashMap::new(),
            ticks: HashMap::new(),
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
        self.ticks.clear();
        self.asked.clear();
        self.items = Rc::default();
        self.given.clear();
        self.folded.clear();
        self.unrolled.clear();
        self.others.clear();
        self.state.update(cx, |s, cx| s.set_files(Vec::new(), cx));
        cx.notify();
    }

    #[must_use]
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The items that are files, not titles or lines of boilerplate.
    fn files(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.is_file())
    }

    fn item(&self, key: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.key() == key)
    }

    /// The files as they are now. Whoever is reading stays where they are.
    pub fn set(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        if self.given == items {
            return;
        }
        self.given = items;
        self.put(cx);
    }

    /// A section's own bar was folded or opened: its files go or come with it.
    fn fold_section(&mut self, k: &str, fold: bool, cx: &mut Context<Self>) {
        let Some(item) = self
            .item(k)
            .filter(|i| i.head.is_some() || i.roll.is_some())
        else {
            return;
        };
        let task = item.task.clone();
        if item.roll.is_some() {
            self.unroll(&task, !fold, cx);
            return;
        }
        if fold {
            self.folded.insert(task);
        } else {
            self.folded.remove(&task);
        }
        self.put(cx);
        self.state.update(cx, |s, cx| s.scroll_to_file(k, cx));
    }

    /// Whether the boilerplate of this task's section is open.
    #[must_use]
    pub fn unrolled(&self, task: &str) -> bool {
        self.unrolled.contains(task)
    }

    /// Shows or folds the boilerplate of a section.
    pub fn unroll(&mut self, task: &str, open: bool, cx: &mut Context<Self>) {
        if open {
            self.unrolled.insert(task.to_owned());
        } else {
            self.unrolled.remove(task);
        }
        self.put(cx);
    }

    /// The same from the list, where the line may be out of sight on the page.
    pub fn go_to_roll(&mut self, task: &str, open: bool, cx: &mut Context<Self>) {
        self.folded.remove(task);
        self.unroll(task, open, cx);
        let line = self
            .items
            .iter()
            .find(|i| i.roll.is_some() && i.task == task);
        if let Some(k) = line.map(Item::key) {
            self.state.update(cx, |s, cx| s.scroll_to_file(&k, cx));
        }
    }

    fn put(&mut self, cx: &mut Context<Self>) {
        let shown = |i: &&Item| {
            i.head.is_some()
                || !i.looks.is_empty()
                || !self.folded.contains(&i.task) && (!i.rolled || self.unrolled.contains(&i.task))
        };
        let items: Vec<Item> = self.given.iter().filter(shown).cloned().collect();
        self.know_notes(cx);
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
            for open in [true, false] {
                let rolls = self.items.iter().filter(|i| i.roll.is_some());
                let rolls = rolls.filter(|i| self.unrolled.contains(&i.task) == open);
                let rolls: Vec<_> = rolls.map(|i| i.key().into()).collect();
                s.set_files_collapsed(rolls, !open, cx);
            }
        });
        self.reopen(cx);
        self.fold_seen(cx);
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
        let first = self.files().next().map(Item::key);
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
            return Some(Place::File(self.over(&k)));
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
        let seen = |id: &str| {
            let (task, id) = id.split_once(OF).unwrap_or_default();
            let notes = self.notes_of(task).read(cx);
            notes.header_cards.borrow().contains(id)
        };
        self.marks
            .1
            .iter()
            .filter(|m| m.path().as_str() == key && m.position().is_none())
            .map(|m| m.id().to_string())
            .any(|id| !id.starts_with(CUT) && !id.starts_with(WARNING) && !seen(&id))
    }

    /// The file whose row is marked in the list.
    #[must_use]
    pub fn here(&self, cx: &App) -> Option<(String, String)> {
        let item = self.at(cx).or_else(|| self.files().next())?;
        Some((item.task.clone(), item.file.path.clone()))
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
    pub fn go(&mut self, task: &str, path: &str, cx: &mut Context<Self>) {
        let k = key(task, path);
        let rolled = self.given.iter().any(|i| i.rolled && i.key() == k);
        let unroll = rolled && self.unrolled.insert(task.to_owned());
        if self.folded.remove(task) || unroll {
            self.put(cx);
        }
        self.state.update(cx, |s, cx| {
            s.set_file_collapsed(&k, false, cx);
            s.scroll_to_file(&k, cx);
        });
        let long = self
            .item(&k)
            .is_some_and(|i| i.text.is_none() && !i.file.binary);
        if long && self.asked.insert(k.clone()) {
            cx.emit(Asks::Text(task.to_owned(), path.to_owned()));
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
        let item = self.at(cx).or_else(|| self.files().next())?;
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
    pub fn answered(&mut self, task: &str, path: &str, cx: &mut Context<Self>) {
        self.asked.remove(&key(task, path));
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

    /// The bar to have at the top for this file's start: its section's title if it is the first,
    /// and for the very first what stands over all.
    fn over(&self, k: &str) -> String {
        let i = self.items.iter().position(|i| i.key() == k).unwrap_or(0);
        let before = self.items.iter().take(i).rev();
        before
            .take_while(|b| b.head.is_some() || !b.looks.is_empty())
            .last()
            .map_or_else(|| k.to_owned(), Item::key)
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
        let bar = self.over(&k);
        self.state.update(cx, |s, cx| {
            // A file still at its start: its first line would be under its own header.
            if top.line() <= start {
                s.scroll_to_file(&bar, cx);
            } else {
                s.scroll_to_line(top, cx);
            }
        });
    }

    // ---- comments ----

    fn all_notes(&self) -> impl Iterator<Item = &Entity<Notes>> {
        std::iter::once(&self.notes).chain(self.others.values().map(|(n, _)| n))
    }

    #[must_use]
    pub fn notes_of(&self, task: &str) -> &Entity<Notes> {
        self.others.get(task).map_or(&self.notes, |(n, _)| n)
    }

    /// Reads the comments on every subtask that has a section.
    fn know_notes(&mut self, cx: &mut Context<Self>) {
        let tasks: HashSet<String> = self.given.iter().map(|i| i.task.clone()).collect();
        self.others.retain(|task, _| tasks.contains(task));
        for task in tasks {
            if task != self.task && !self.others.contains_key(&task) {
                let notes = cx.new(|cx| Notes::new(&task, cx));
                let sub = cx.observe(&notes, |_, _, cx| cx.notify());
                self.others.insert(task, (notes, sub));
            }
        }
    }

    pub fn fetch_notes(&self, cx: &mut App) {
        for (notes, _) in self.others.values() {
            notes.update(cx, Notes::fetch);
        }
    }

    /// The subtasks with comments not sent yet, or news about them, in the page's order.
    #[must_use]
    pub fn talking(&self, cx: &App) -> Vec<(String, Entity<Notes>)> {
        let heads = self
            .given
            .iter()
            .filter_map(|i| Some((&i.head.as_ref()?.title, &i.task)));
        heads
            .filter_map(|(title, task)| Some((title, &self.others.get(task)?.0)))
            .filter(|(_, n)| {
                let n = n.read(cx);
                n.notice.is_some() || !n.drafts(cx).is_empty()
            })
            .map(|(title, n)| (title.clone(), n.clone()))
            .collect()
    }

    /// Every comment at its line, under the name its file has on this page.
    fn place_notes(&mut self, cx: &mut Context<Self>) {
        let v = self.all_notes().map(|n| n.read(cx).version()).sum();
        if self.marks.0 == v {
            return;
        }
        let mut out = self.look_marks();
        for (i, item) in self.items.iter().enumerate() {
            if !item.is_file() {
                continue;
            }
            let k = item.key();
            let text = item.text.as_deref().unwrap_or_default();
            if flipped::in_patch(text).is_some() {
                out.push(DiffAnnotation::file(format!("{WARNING}{k}"), k.clone()));
            }
            if item.cut {
                out.push(DiffAnnotation::file(format!("{CUT}{k}"), k.clone()));
            }
            let mut whose = vec![item.task.as_str()];
            // What was said on the main task stands under the last change of that file.
            let again = |later: &Item| later.file.path == item.file.path;
            if item.task != self.task && !self.items.iter().skip(i + 1).any(again) {
                whose.push(&self.task);
            }
            for task in whose {
                let marks = self
                    .notes_of(task)
                    .read(cx)
                    .marks(&item.file.path, text, cx);
                out.extend(marks.into_iter().map(|m| {
                    let id = format!("{task}{OF}{}", m.id());
                    match m.position() {
                        Some(at) => DiffAnnotation::line(
                            id,
                            DiffLinePosition::new(k.clone(), at.side(), at.line()),
                        ),
                        None => DiffAnnotation::file(id, k.clone()),
                    }
                }));
            }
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
                if !again || !m.id().to_string().ends_with(&format!("{OF}{NEW}")) {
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

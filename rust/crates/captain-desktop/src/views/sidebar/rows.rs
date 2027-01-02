//! Which task rows the sidebar shows and which is selected. The rules are the TUI's (#418, Luke
//! 12/20): the current main task shows its subtasks without being asked, moving to another main
//! task folds everything else back up, and a tree folded by hand stays folded while current. A
//! subtask with subtasks of its own opens when it is gone to. Finished main tasks stand at the
//! bottom under one line, folded unless the person opened it (Luke 12/29).

use std::collections::{HashMap, HashSet};

use super::rollup::Rollup;
use crate::store::model::{Data, Node};
use crate::views::status::Status;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row<'a> {
    pub node: &'a Node,
    pub depth: usize,
    /// It has subtasks: the view draws a disclosure triangle.
    pub has_children: bool,
    pub open: bool,
}

/// A row's place in the list, from the top. While its tree opens or closes, `shown` is how much of
/// `height` is out from under the edge that moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line<'a> {
    pub row: Row<'a>,
    pub y: f32,
    pub height: f32,
    pub shown: f32,
}

impl Line<'_> {
    #[must_use]
    pub fn bottom(&self) -> f32 {
        self.y + self.shown
    }
}

/// The rows laid out.
#[derive(Debug)]
pub struct Layout<'a> {
    pub lines: Vec<Line<'a>>,
    /// Where the line over the finished ones is, if there are any.
    pub done_at: Option<f32>,
    pub height: f32,
}

/// The finished main tasks.
#[derive(Debug, Default, Clone)]
pub struct Done {
    pub ids: HashSet<String>,
    pub open: bool,
    /// The main task of the page: its row shows, folded or not, so that the page has one.
    pub on: Option<String>,
}

/// How tall the line over them is, and what it is called where trees open and close.
pub const DONE: f32 = 32.;
pub const DONE_TREE: &str = "done";

/// How tall a task's row is.
pub type Height<'f> = &'f mut dyn FnMut(&Row) -> f32;
/// How far a task's tree is open now (0 to 1), given whether it should be.
pub type Openness<'f> = &'f mut dyn FnMut(&str, bool) -> f32;

#[derive(Debug, Default, Clone)]
pub struct Rows {
    sel: Option<String>,
    expanded: HashSet<String>,
    /// Trees folded by hand while current.
    folded: HashSet<String>,
    pub done: Done,
    /// The place of each main task's group, by [`Rows::regroup`].
    groups: HashMap<String, u8>,
}

impl Rows {
    /// Visible rows, depth-first: main tasks and the children of open ones; archived ones are gone.
    #[must_use]
    pub fn rows<'a>(&self, d: &'a Data) -> Vec<Row<'a>> {
        let lines = self.lines(d, &mut |_| 1., &mut |_, open| if open { 1. } else { 0. });
        lines.into_iter().map(|l| l.row).collect()
    }

    /// The visible rows laid out under each other, those of a tree still closing too.
    pub fn lines<'a>(&self, d: &'a Data, height: Height, openness: Openness) -> Vec<Line<'a>> {
        self.layout(d, height, openness).lines
    }

    pub fn layout<'a>(&self, d: &'a Data, height: Height, openness: Openness) -> Layout<'a> {
        // One pass over the tasks, not one for every row: this runs on every redraw.
        let mut kids: Kids = HashMap::new();
        for n in d.nodes.iter().filter(|n| n.archived_at.is_none()) {
            kids.entry(n.parent_id.as_deref()).or_default().push(n);
        }
        let mut walk = Walk {
            kids: &kids,
            open: self.open(d),
            height,
            openness,
            y: 0.,
            out: Vec::new(),
        };
        let top = kids.get(&None).into_iter().flatten().copied();
        let (done, going): (Vec<&Node>, Vec<&Node>) =
            top.partition(|n| self.done.ids.contains(&n.id));
        for n in self.grouped(going) {
            walk.task(n, 0);
        }
        let mut done_at = None;
        if !done.is_empty() {
            done_at = Some(walk.y);
            walk.y += DONE;
            let share = (walk.openness)(DONE_TREE, self.done.open);
            if share > 0. {
                walk.under(&done, 0, share);
            } else if let Some(n) = done.iter().find(|n| self.done.on.as_ref() == Some(&n.id)) {
                walk.task(n, 0);
            }
        }
        Layout {
            lines: walk.out,
            done_at,
            height: walk.y,
        }
    }

    /// Puts the main tasks that wait for the person first, then those at work, those nobody is on, and
    /// the finished ones; within each the order stays. Only when the person comes back: rows that move
    /// with every change of state would have to be looked for each time.
    pub fn regroup(&mut self, d: &Data) {
        let below = Rollup::new(d);
        let group = |n: &Node| match below.kept(d, n) {
            Status::NeedsYou | Status::Failed | Status::Blocked => 0,
            Status::Running
            | Status::Verifying
            | Status::PlanCheck
            | Status::Planning
            | Status::Preparing => 1,
            Status::Done | Status::Cancelled | Status::Archived => 3,
            _ => 2,
        };
        self.groups = d.top_level().map(|n| (n.id.clone(), group(n))).collect();
    }

    /// A task made since then stands with those at work: somebody is about to be.
    fn grouped<'a>(&self, mut tasks: Vec<&'a Node>) -> Vec<&'a Node> {
        if !self.groups.is_empty() {
            tasks.sort_by_key(|n| self.groups.get(&n.id).copied().unwrap_or(1));
        }
        tasks
    }

    /// The selected task, while it is still shown; else the first row.
    #[must_use]
    pub fn selected<'a>(&self, d: &'a Data) -> Option<&'a Node> {
        let rows = self.rows(d);
        self.sel
            .as_deref()
            .and_then(|s| rows.iter().find(|r| r.node.id == s))
            .or_else(|| rows.first())
            .map(|r| r.node)
    }

    /// Selects a task; one in another main task folds everything else back up.
    pub fn select(&mut self, d: &Data, id: &str) {
        if self.current_root(d).as_deref() != Some(d.root_of(id)) {
            self.expanded.clear();
            self.folded.clear();
        }
        self.sel = Some(id.to_owned());
    }

    /// The page went to task `id`: selects it and opens every tree above it, so that its row is
    /// there to be marked, and its own unless that was folded by hand.
    pub fn go(&mut self, d: &Data, id: &str) {
        self.select(d, id);
        if !self.folded.contains(id) {
            self.expanded.insert(id.to_owned());
        }
        let mut up = d.node(id).and_then(|n| n.parent_id.as_deref());
        while let Some(p) = up {
            self.folded.remove(p);
            self.expanded.insert(p.to_owned());
            up = d.node(p).and_then(|n| n.parent_id.as_deref());
        }
    }

    /// A finished tree got more work: it unfolds, so that the new subtask is seen, folded by hand or
    /// not. While the person is `on_a_task` of another tree, that one stays the open one.
    pub fn grew(&mut self, d: &Data, root: &str, on_a_task: bool) {
        if self.current_root(d).as_deref() != Some(root) {
            if on_a_task {
                return;
            }
            self.select(d, root);
        }
        self.folded.remove(root);
    }

    /// The disclosure triangle: selects the task and folds or unfolds its tree.
    pub fn toggle(&mut self, d: &Data, id: &str) {
        // Read first: selecting another main task opens it, and it was then folded again (Y24).
        let was_open = self.open(d).contains(id);
        self.select(d, id);
        if was_open {
            self.expanded.remove(id);
            self.folded.insert(id.to_owned());
        } else if d.children(id).next().is_some() {
            self.folded.remove(id);
            self.expanded.insert(id.to_owned());
        }
    }

    /// The task in the row under `id`'s, or over it. While `id` is folded away its row is that of
    /// the closest task above it that shows.
    #[must_use]
    pub fn beside<'a>(&self, d: &'a Data, id: &str, down: bool) -> Option<&'a Node> {
        let rows = self.rows(d);
        let mut up = Some(id);
        while let Some(at) = up {
            if let Some(i) = rows.iter().position(|r| r.node.id == at) {
                let to = match (down, at == id) {
                    (true, _) => i + 1,
                    (false, true) => i.checked_sub(1)?,
                    (false, false) => i,
                };
                return rows.get(to).map(|r| r.node);
            }
            up = d.node(at).and_then(|n| n.parent_id.as_deref());
        }
        None
    }

    /// The main task the person is on: the selected task's, or the first before any pick.
    #[must_use]
    pub fn current_root(&self, d: &Data) -> Option<String> {
        if let Some(s) = self.sel.as_deref().filter(|s| d.node(s).is_some()) {
            return Some(d.root_of(s).to_owned());
        }
        let going = d.top_level().filter(|n| !self.done.ids.contains(&n.id));
        let first = self.grouped(going.collect()).first().copied();
        first.map(|n| n.id.clone())
    }

    pub(super) fn open(&self, d: &Data) -> HashSet<String> {
        let mut open = self.expanded.clone();
        if let Some(r) = self.current_root(d).filter(|r| !self.folded.contains(r)) {
            open.insert(r);
        }
        open
    }
}

/// Unarchived tasks by parent, in the store's order.
type Kids<'a> = HashMap<Option<&'a str>, Vec<&'a Node>>;

struct Walk<'a, 'f> {
    kids: &'f Kids<'a>,
    open: HashSet<String>,
    height: Height<'f>,
    openness: Openness<'f>,
    /// Where the next row goes.
    y: f32,
    out: Vec<Line<'a>>,
}

impl<'a> Walk<'a, '_> {
    fn task(&mut self, node: &'a Node, depth: usize) {
        let all = self.kids;
        let kids = all
            .get(&Some(node.id.as_str()))
            .map_or(&[][..], Vec::as_slice);
        let row = Row {
            node,
            depth,
            has_children: !kids.is_empty(),
            open: self.open.contains(&node.id),
        };
        let height = (self.height)(&row);
        self.out.push(Line {
            row,
            y: self.y,
            height,
            shown: height,
        });
        self.y += height;
        if kids.is_empty() {
            return;
        }
        let share = (self.openness)(&node.id, row.open);
        if share > 0. {
            self.under(kids, depth + 1, share);
        }
    }

    /// The rows of `kids`, `share` of them out from under the edge.
    fn under(&mut self, kids: &[&'a Node], depth: usize, share: f32) {
        let (top, first) = (self.y, self.out.len());
        for c in kids {
            self.task(c, depth);
        }
        if share < 1. {
            let edge = top + (self.y - top) * share;
            self.out.retain(|l| l.y < edge);
            for l in self.out.iter_mut().skip(first) {
                l.shown = l.shown.min(edge - l.y);
            }
            self.y = edge;
        }
    }
}

//! The PR at the end of a subtask's row (Luke picked it 12/31: "which subtask did what"): its own,
//! or, in grey, the PR of a task above it that its work went into. What went into what is git's
//! word (`code.diff`), not a guess: a subtask that only ran the tests is in no PR.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde_json::Value;

use super::prs::{Known, one};
use crate::store::model::{Data, Node};
use crate::tf;
use crate::ui::tone::Tone;
use crate::views::task::prs::{Act, Shape};

/// How often a diff is asked for that lacks a finished subtask: its merge takes a moment.
const TRIES: u8 = 3;

/// What a press on it opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum To {
    GitHub(String),
    /// The list of its PRs: it has several.
    List,
    /// What the subtask itself changed.
    Change,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    /// None for the PR of a task above it.
    pub shape: Option<Shape>,
    pub colour: Tone,
    /// `#214`, `#214 +1`, `↳ #214`.
    pub which: String,
    pub to: To,
    /// All of it in words, for the pointer and for screen readers.
    pub text: String,
}

/// Which finished subtasks changed what is on a task's branch, by that task.
#[derive(Debug, Default)]
pub struct Parts(HashMap<String, Part>);

#[derive(Debug, Default)]
struct Part {
    /// The finished subtasks when it was read.
    done: Vec<String>,
    brought: HashSet<String>,
    /// How often one of them was not on the branch yet.
    missed: u8,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Diff {
    files: Vec<File>,
    pending: Vec<Pending>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct File {
    tasks: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Pending {
    task_id: String,
}

impl Parts {
    /// The next task whose diff is needed for the rows of the trees in `open`. It costs the daemon
    /// several git runs a subtask, so only once for each subtask that finishes, and `again`, after
    /// a while, where one was not merged yet.
    #[must_use]
    pub fn next(
        &self,
        d: &Data,
        known: &Known,
        open: &HashSet<String>,
        again: bool,
    ) -> Option<String> {
        let mut need: Vec<&str> = Vec::new();
        for id in open {
            let bare = |n: &Node| is_done(n) && known.own(d.root_of(&n.id), &n.id).is_empty();
            if d.children(id).any(bare) {
                need.extend(up_to_pr(d, known, id).into_iter().flatten());
            }
        }
        need.sort_unstable();
        let stale = |id: &&str| match self.0.get(*id) {
            None => true,
            Some(p) => p.done != done(d, id) || (again && (1..TRIES).contains(&p.missed)),
        };
        need.into_iter().find(stale).map(str::to_owned)
    }

    /// `diff` is None when the daemon had none.
    pub fn read(&mut self, id: &str, done: Vec<String>, diff: Option<&Value>) {
        let diff = diff.and_then(|v| Diff::deserialize(v).ok());
        let was = self.0.remove(id).filter(|p| p.done == done);
        let missed = was.as_ref().map_or(0, |p| p.missed);
        let part = match diff {
            Some(diff) => Part {
                missed: if diff.pending.iter().any(|p| done.contains(&p.task_id)) {
                    missed + 1
                } else {
                    0
                },
                brought: diff.files.into_iter().flat_map(|f| f.tasks).collect(),
                done,
            },
            None => Part {
                brought: was.map(|p| p.brought).unwrap_or_default(),
                done,
                missed: missed + 1,
            },
        };
        self.0.insert(id.to_owned(), part);
    }

    fn brought(&self, parent: &str, id: &str) -> bool {
        self.0.get(parent).is_some_and(|p| p.brought.contains(id))
    }
}

fn is_done(n: &Node) -> bool {
    n.display_state == "done"
}

/// The finished subtasks of `id`.
#[must_use]
pub fn done(d: &Data, id: &str) -> Vec<String> {
    let done = d.children(id).filter(|n| is_done(n));
    let mut ids: Vec<String> = done.map(|n| n.id.clone()).collect();
    ids.sort_unstable();
    ids
}

/// `id` and the tasks above it up to the closest one with a PR of its own; None without one.
fn up_to_pr<'a>(d: &'a Data, known: &Known, id: &'a str) -> Option<Vec<&'a str>> {
    let root = d.root_of(id);
    let mut path = vec![id];
    let mut at = id;
    while known.own(root, at).is_empty() {
        at = d.node(at)?.parent_id.as_deref()?;
        path.push(at);
    }
    Some(path)
}

/// What stands at the end of `n`'s row; None where no PR has its work, or it is not known which.
#[must_use]
pub fn end(d: &Data, known: &Known, parts: &Parts, n: &Node) -> Option<End> {
    let root = d.root_of(&n.id);
    let own = known.own(root, &n.id);
    if let Some(first) = own.first() {
        let Act::Open(url) = &first.act else {
            return None;
        };
        let more = own.len() - 1;
        let number = number(first.number.as_deref());
        return Some(End {
            shape: Some(first.shape),
            colour: first.colour,
            which: match more {
                0 => number,
                _ => format!("{number} +{more}"),
            },
            to: match more {
                0 => To::GitHub(url.clone()),
                _ => To::List,
            },
            text: one(first).text,
        });
    }
    if !is_done(n) {
        return None;
    }
    let mut at = n;
    let holder = loop {
        let above = d.node(at.parent_id.as_deref()?)?;
        if !parts.brought(&above.id, &at.id) {
            return None;
        }
        if !known.own(root, &above.id).is_empty() {
            break above;
        }
        at = above;
    };
    let prs = known.own(root, &holder.id);
    // One closed without a merge has nobody's work, and of two it could be either.
    let mut left = prs.iter().filter(|r| r.shape != Shape::Closed);
    let (Some(pr), None) = (left.next(), left.next()) else {
        return None;
    };
    let (number, title) = (number(pr.number.as_deref()), &holder.title);
    Some(End {
        shape: None,
        colour: Tone::Muted,
        which: format!("↳ {number}"),
        to: To::Change,
        text: tf!(
            "在「{title}」的 PR {number} 里，点开看它改了什么",
            "In PR {number} of “{title}”. Click to see what it changed"
        ),
    })
}

fn number(n: Option<&str>) -> String {
    n.map_or_else(|| "PR".to_owned(), |n| format!("#{n}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    /// A main task with two finished parts, the second of which has a finished one of its own.
    fn data() -> Data {
        let node = |id: &str, parent: Option<&str>| Node {
            id: id.into(),
            title: format!("“{id}”"),
            parent_id: parent.map(Into::into),
            display_state: "done".into(),
            ..Node::default()
        };
        Data {
            nodes: vec![
                node("root", None),
                node("a", Some("root")),
                node("b", Some("root")),
                node("b1", Some("b")),
            ],
            ..Data::default()
        }
    }

    fn known(prs: &[(&str, u32, &str)]) -> Known {
        let items = prs.iter().map(|(task, n, state)| {
            json!({"taskId": task, "url": format!("https://github.com/o/r/pull/{n}"),
                "key": format!("o/r#{n}"), "title": "x", "doing": {"state": "none"},
                "status": {"state": state, "draft": false, "checks": "SUCCESS",
                    "review": null, "mergeable": "MERGEABLE", "headSha": "a"}})
        });
        let items: Vec<Value> = items.collect();
        Known::read(&json!({"trees": [{"rootId": "root", "items": items, "failed": []}]}))
    }

    fn parts(d: &Data, all: &[(&str, &[&str])]) -> Parts {
        let mut parts = Parts::default();
        for (id, brought) in all {
            let diff = json!({"files": [{"path": "f", "tasks": brought}]});
            parts.read(id, done(d, id), Some(&diff));
        }
        parts
    }

    fn which(d: &Data, known: &Known, parts: &Parts, id: &str) -> Option<String> {
        end(d, known, parts, d.node(id).unwrap()).map(|e| e.which)
    }

    #[test]
    fn its_own_pr_opens_on_github_and_several_open_their_list() {
        let (d, none) = (data(), Parts::default());
        let k = known(&[("a", 5, "MERGED"), ("b", 6, "OPEN"), ("b", 7, "MERGED")]);
        let a = end(&d, &k, &none, d.node("a").unwrap()).unwrap();
        assert_eq!((a.which.as_str(), a.colour), ("#5", Tone::Merged));
        assert_eq!(a.to, To::GitHub("https://github.com/o/r/pull/5".into()));
        assert_eq!(a.text, "#5 · 已合并");
        let b = end(&d, &k, &none, d.node("b").unwrap()).unwrap();
        assert_eq!((b.which.as_str(), b.colour), ("#6 +1", Tone::Success));
        assert_eq!(b.to, To::List);
    }

    #[test]
    fn work_in_the_main_tasks_pr_says_so_only_when_git_does() {
        let d = data();
        let k = known(&[("root", 214, "OPEN")]);
        assert_eq!(which(&d, &k, &Parts::default(), "a"), None);
        let p = parts(&d, &[("root", &["b"]), ("b", &["b1"])]);
        // It changed nothing: a run of the tests, say.
        assert_eq!(which(&d, &k, &p, "a"), None);
        assert_eq!(which(&d, &k, &p, "b").as_deref(), Some("↳ #214"));
        assert_eq!(which(&d, &k, &p, "b1").as_deref(), Some("↳ #214"));
        // What it is part of never got there.
        let p = parts(&d, &[("root", &["a"]), ("b", &["b1"])]);
        assert_eq!(which(&d, &k, &p, "b1"), None);
        // The closest PR has it.
        let k = known(&[("root", 214, "OPEN"), ("b", 9, "MERGED")]);
        assert_eq!(which(&d, &k, &p, "b1").as_deref(), Some("↳ #9"));
        let mut again = data();
        again.nodes[1].display_state = "running".into();
        assert_eq!(which(&again, &k, &p, "a"), None);
    }

    #[test]
    fn of_two_prs_it_names_none_but_a_closed_one_does_not_count() {
        let d = data();
        let p = parts(&d, &[("root", &["a"])]);
        let two = known(&[("root", 1, "MERGED"), ("root", 2, "OPEN")]);
        assert_eq!(which(&d, &two, &p, "a"), None);
        let redone = known(&[("root", 1, "CLOSED"), ("root", 2, "OPEN")]);
        assert_eq!(which(&d, &redone, &p, "a").as_deref(), Some("↳ #2"));
        let closed = known(&[("root", 1, "CLOSED")]);
        assert_eq!(which(&d, &closed, &p, "a"), None);
    }

    #[test]
    fn git_is_asked_once_for_what_shows() {
        let mut d = data();
        let k = known(&[("root", 214, "OPEN")]);
        let open = |ids: &[&str]| ids.iter().map(|&i| i.to_owned()).collect::<HashSet<_>>();
        let mut p = Parts::default();
        assert_eq!(p.next(&d, &k, &open(&[]), true), None);
        assert_eq!(p.next(&d, &Known::default(), &open(&["root"]), true), None);
        // Whether the part itself is in the PR counts too.
        assert_eq!(p.next(&d, &k, &open(&["b"]), false).as_deref(), Some("b"));
        p.read("b", done(&d, "b"), Some(&json!({"files": []})));
        assert_eq!(p.next(&d, &k, &open(&["b"]), true).as_deref(), Some("root"));
        // One is not merged yet: asked for again later, but not for ever.
        let early = json!({"files": [], "pending": [{"taskId": "a"}]});
        for asked in 1..=TRIES {
            p.read("root", done(&d, "root"), Some(&early));
            assert_eq!(p.next(&d, &k, &open(&["root"]), false), None);
            let again = p.next(&d, &k, &open(&["root"]), true);
            assert_eq!(again.is_some(), asked < TRIES);
        }
        d.nodes[1].display_state = "running".into();
        assert_eq!(
            p.next(&d, &k, &open(&["root"]), false).as_deref(),
            Some("root")
        );
        // Each has a PR of its own: nothing to find out.
        let k = known(&[("root", 1, "OPEN"), ("a", 2, "OPEN"), ("b", 3, "OPEN")]);
        assert_eq!(Parts::default().next(&d, &k, &open(&["root"]), true), None);
    }

    #[test]
    fn a_failed_read_keeps_what_was_known() {
        let d = data();
        let k = known(&[("root", 214, "OPEN")]);
        let mut p = parts(&d, &[("root", &["a"])]);
        p.read("root", done(&d, "root"), None);
        assert_eq!(which(&d, &k, &p, "a").as_deref(), Some("↳ #214"));
    }
}

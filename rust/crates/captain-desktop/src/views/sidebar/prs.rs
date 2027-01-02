//! What the line under a main task's title says of its PRs and its subtasks' (Luke picked it
//! 12/29): how many there are and the one thing about them that matters most. The words for a
//! single PR are the PR list's ([`crate::views::task::prs`]).

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde_json::Value;

use crate::store::model::{Data, Delivery};
use crate::ui::tone::Tone;
use crate::views::task::prs::{self, Act, Look, Prs, Row, Shape, Words};
use crate::{t, tf};

/// An icon for each PR in the colour of where it stands, `5 PRs`, and in words only what is wrong:
/// `#88` alone is one that goes well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The most pressing first, [`MARKS`] at most.
    pub marks: Vec<(Shape, Tone)>,
    /// None for finished work that got no PR, which the words say.
    pub which: Option<Words>,
    pub said: Option<Words>,
    /// How many of how many are neither merged nor closed.
    open: (usize, usize),
    /// All of it in words, for the pointer and for screen readers.
    pub text: String,
}

impl Line {
    /// The line of finished work: that it is not in yet is all that is left to say (Luke, 12/30:
    /// a grey tick did not say it).
    #[must_use]
    pub fn of_finished(mut self) -> Self {
        let words = match self.open {
            (0, _) => return self,
            (n, all) if n == all => not_merged().to_owned(),
            (n, _) => tf!("{n} 个还没合并", "{n} not merged yet"),
        };
        self.said.get_or_insert((words, Tone::Muted));
        self
    }
}

#[must_use]
pub fn not_merged() -> &'static str {
    t!("还没合并", "not merged yet")
}

/// More icons than this would push the words out of a narrow sidebar.
const MARKS: usize = 5;

/// `task.allPrs`, by main task.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Known(HashMap<String, Prs>);

impl Known {
    /// A tree that cannot be read is left out.
    #[must_use]
    pub fn read(result: &Value) -> Self {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Root {
            root_id: String,
        }
        let trees = result.get("trees").and_then(Value::as_array);
        let trees = trees.into_iter().flatten().filter_map(|t| {
            let root = Root::deserialize(t).ok()?;
            Some((root.root_id, prs::read(t)))
        });
        Self(trees.collect())
    }

    /// The PRs of one task in the tree of `root`, without its subtasks', the most pressing first.
    #[must_use]
    pub fn own(&self, root: &str, task: &str) -> Vec<Row> {
        let items = self.0.get(root).into_iter().flat_map(|p| &p.items);
        let own = Prs {
            items: items.filter(|p| p.task_id == task).cloned().collect(),
            failed: Vec::new(),
        };
        prs::rows(&own, task, &|_| None, &Look::default(), 0)
    }

    /// Those of a main task and its subtasks that are neither merged nor closed, most pressing first.
    #[must_use]
    pub fn not_in(&self, root: &str) -> Vec<Row> {
        let all = self.0.get(root);
        let rows = all.map(|p| prs::rows(p, root, &|_| None, &Look::default(), 0));
        let open = rows.into_iter().flatten().filter(|r| !r.ended());
        open.collect()
    }

    #[must_use]
    pub fn line(&self, d: &Data, root: &str) -> Option<Line> {
        let title = |id: &str| d.node(id).map(|n| n.title.clone());
        // Nothing the line says depends on the time.
        let rows = prs::rows(self.0.get(root)?, root, &title, &Look::default(), 0);
        line(&rows)
    }

    /// The work is not in yet, as far as anyone knows: a PR is open on GitHub or could not be read,
    /// or there is none because it could not be opened.
    #[must_use]
    pub fn is_open(&self, root: &str) -> bool {
        // One that is not on github.com is never read.
        let open = |p: &prs::Pr| match &p.status {
            Some(s) => s.state == "OPEN",
            None => p.key.is_some(),
        };
        let of = |p: &Prs| !p.failed.is_empty() || p.items.iter().any(open);
        self.0.get(root).is_some_and(of)
    }

    /// For the marks: every main task with a PR that is not in, its own or a subtask's, and every
    /// subtask with one of its own.
    #[must_use]
    pub fn deliveries(&self) -> HashMap<String, Delivery> {
        let mut out = HashMap::new();
        for (root, prs) in &self.0 {
            let subs = prs.items.iter().map(|p| &p.task_id);
            for task in subs.filter(|t| *t != root).collect::<HashSet<_>>() {
                let own = prs.items.iter().filter(|p| p.task_id == *task);
                let own = Prs {
                    items: own.cloned().collect(),
                    failed: Vec::new(),
                };
                out.insert(task.clone(), delivery(&own, task));
            }
            out.insert(root.clone(), delivery(prs, root));
        }
        out.retain(|_, d| *d != Delivery::Over);
        out
    }
}

/// Whether the PRs of `task` are in ([`Prs::not_in`]), and if not, whether one is red, which it is
/// only while no agent is on it.
fn delivery(prs: &Prs, task: &str) -> Delivery {
    if !prs.not_in() {
        return Delivery::Over;
    }
    let rows = prs::rows(prs, task, &|_| None, &Look::default(), 0);
    let stuck = |r: &Row| matches!(r.act, Act::Open(_)) && r.state.1 == Tone::Failed;
    if rows.iter().any(|r| !r.ended() && stuck(r)) {
        Delivery::Stuck
    } else {
        Delivery::Open
    }
}

/// The most pressing first.
const URGENT: [Tone; 4] = [Tone::Failed, Tone::Waiting, Tone::Caution, Tone::Running];

fn line(rows: &[Row]) -> Option<Line> {
    let marks = rows
        .iter()
        .take(MARKS)
        .map(|r| (r.shape, r.colour))
        .collect();
    let not_in = rows.iter().filter(|r| !r.ended()).count();
    let count = (not_in, rows.len());
    if let [pr] = rows {
        return Some(one(pr));
    }
    let open: Vec<&Row> = rows.iter().filter(|r| !r.ended()).collect();
    let (words, tone) = if open.is_empty() {
        let merged = rows.first()?.colour == Tone::Merged;
        let text = if merged && rows.iter().all(|r| r.colour == Tone::Merged) {
            t!("都合并了", "all merged")
        } else {
            t!("都合并或关闭了", "all merged or closed")
        };
        (text.to_owned(), Tone::Muted)
    } else {
        most_pressing(&open)
    };
    let which = tf!("{} 个 PR", "{} PRs", rows.len());
    // Those that went well say so by their colour; one closed without a merge does not.
    let told = match tone {
        Tone::Muted => open.is_empty() && rows.iter().any(|r| !r.plain),
        tone => open.iter().any(|r| !r.plain && r.state.1 == tone),
    };
    Some(Line {
        marks,
        open: count,
        text: format!("{which} · {words}"),
        which: Some((which, Tone::Muted)),
        said: told.then_some((words, tone)),
    })
}

/// The line for a single PR.
pub(super) fn one(pr: &Row) -> Line {
    let number = pr.number.as_ref().map_or("PR".into(), |n| format!("#{n}"));
    let which = matches!(pr.act, Act::Open(_)).then_some(number);
    let (state, tone) = &pr.state;
    let on_it = pr.brief.map(|who| format!(" · {who}"));
    let words = format!("{state}{}", on_it.unwrap_or_default());
    Line {
        marks: vec![(pr.shape, pr.colour)],
        open: (usize::from(!pr.ended()), 1),
        text: match &which {
            Some(which) => format!("{which} · {words}"),
            None => words.clone(),
        },
        which: which.map(|w| (w, pr.colour)),
        said: (!pr.plain).then_some((words, *tone)),
    }
}

fn most_pressing(open: &[&Row]) -> Words {
    let of = |tone: Tone| -> Vec<&Row> {
        let these = open.iter().filter(|r| r.state.1 == tone);
        these.copied().collect()
    };
    let urgent = URGENT.into_iter().map(|tone| (tone, of(tone)));
    let Some((tone, these)) = urgent.into_iter().find(|(_, these)| !these.is_empty()) else {
        let text = shared(open).unwrap_or_else(|| tf!("{} 个开着", "{} open", open.len()));
        return (text, Tone::Muted);
    };
    let n = these.len();
    let text = match tone {
        Tone::Failed => tf!("{n} 个失败", "{n} failed"),
        Tone::Waiting => shared(&these).unwrap_or_else(|| tf!("{n} 个等你", "{n} need you")),
        Tone::Caution => tf!("{n} 个有问题", "{n} with problems"),
        _ => tf!("{n} 个在跑", "{n} running"),
    };
    (text, tone)
}

/// `2 ready to merge`, when all of them stand at the same.
fn shared(these: &[&Row]) -> Option<String> {
    let word = &these.first()?.state.0;
    let (n, low) = (these.len(), word.to_lowercase());
    (these.iter().all(|r| r.state.0 == *word)).then(|| tf!("{n} 个{word}", "{n} {low}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    fn pr(n: u32, state: &str, about: &Value) -> Value {
        let mut status = json!({"state": state, "draft": false, "checks": "SUCCESS",
            "review": null, "mergeable": "MERGEABLE", "headSha": "a"});
        for (k, v) in about.as_object().unwrap() {
            status[k] = v.clone();
        }
        json!({"taskId": "t_1", "url": format!("https://github.com/o/r/pull/{n}"),
            "key": format!("o/r#{n}"), "title": "x", "status": status,
            "doing": {"state": "none"}})
    }

    fn drawn(items: &Value) -> Option<Line> {
        let known = Known::read(&json!({"trees": [{"rootId": "t_1", "items": items,
            "failed": []}]}));
        known.line(&Data::default(), "t_1")
    }

    /// All of it in words, and the colour of those that show.
    fn said(items: &Value) -> Option<(String, Option<Tone>)> {
        let line = drawn(items)?;
        Some((line.text, line.said.map(|s| s.1)))
    }

    #[test]
    fn a_colour_says_where_a_pr_stands_and_words_only_what_is_wrong() {
        let marks = |line: &Line| line.marks.iter().map(|m| m.1).collect::<Vec<_>>();
        for (state, about, colour, words) in [
            ("OPEN", json!({"draft": true}), Tone::Muted, None),
            ("OPEN", json!({"checks": "PENDING"}), Tone::Success, None),
            ("OPEN", json!({"review": "APPROVED"}), Tone::Success, None),
            ("MERGED", json!({}), Tone::Merged, None),
            ("CLOSED", json!({}), Tone::Muted, Some("已关闭")),
            (
                "OPEN",
                json!({"draft": true, "mergeable": "CONFLICTING"}),
                Tone::Failed,
                Some("有冲突"),
            ),
        ] {
            let line = drawn(&json!([pr(88, state, &about)])).unwrap();
            assert_eq!(marks(&line), [colour]);
            assert_eq!(line.which, Some(("#88".into(), colour)));
            assert_eq!(line.said.as_ref().map(|s| s.0.as_str()), words);
        }
        let (open, merged) = (pr(1, "OPEN", &json!({})), pr(2, "MERGED", &json!({})));
        let failed = pr(3, "OPEN", &json!({"checks": "FAILURE"}));
        let line = drawn(&json!([open, merged])).unwrap();
        assert_eq!(marks(&line), [Tone::Success, Tone::Merged]);
        assert_eq!(line.said, None);
        let line = drawn(&json!([open, merged, failed, merged, merged, merged])).unwrap();
        assert_eq!(line.marks.len(), MARKS);
        assert_eq!(line.said, Some(("1 个失败".into(), Tone::Failed)));
    }

    #[test]
    fn one_pr_says_its_number_and_where_it_stands() {
        let one = |state, about| said(&json!([pr(88, state, &about)])).unwrap();
        let running = one("OPEN", json!({"checks": "PENDING"}));
        assert_eq!(running, ("#88 · CI 在跑".into(), None));
        let ready = one("OPEN", json!({"review": "APPROVED"}));
        assert_eq!(ready.0, "#88 · 已批准");
        // Over: nothing here asks to be looked at.
        assert_eq!(one("MERGED", json!({})), ("#88 · 已合并".into(), None));
    }

    #[test]
    fn every_state_of_a_pr_has_a_shape_of_its_own() {
        let draft = json!({"draft": true});
        for (state, about, shape) in [
            ("OPEN", &draft, Shape::Draft),
            ("OPEN", &json!({}), Shape::Open),
            ("MERGED", &json!({}), Shape::Merged),
            ("CLOSED", &json!({}), Shape::Closed),
            // GitHub leaves the mark of a draft on one that was closed as such.
            ("CLOSED", &draft, Shape::Closed),
        ] {
            let line = drawn(&json!([pr(88, state, about)])).unwrap();
            assert_eq!(line.marks[0].0, shape, "{state}");
        }
    }

    #[test]
    fn one_that_needs_work_says_who_is_on_it() {
        for (doing, words, tone) in [
            ("nobody", "#88 · CI 没过 · 没人在处理", Tone::Failed),
            ("told", "#88 · CI 没过 · 已告诉 agent", Tone::Caution),
            ("watching", "#88 · CI 没过 · 已推修改", Tone::Caution),
            ("you", "#88 · CI 没过 · 等你处理", Tone::Failed),
        ] {
            let mut p = pr(88, "OPEN", &json!({"checks": "FAILURE"}));
            p["doing"] = json!({"state": doing, "about": "ci"});
            assert_eq!(said(&json!([p])), Some((words.into(), Some(tone))));
        }
    }

    #[test]
    fn several_say_only_what_matters_most() {
        let failed = pr(1, "OPEN", &json!({"checks": "FAILURE"}));
        let running = pr(2, "OPEN", &json!({"checks": "PENDING"}));
        let review = pr(3, "OPEN", &json!({"review": "REVIEW_REQUIRED"}));
        let merged = pr(4, "MERGED", &json!({}));
        let closed = pr(5, "CLOSED", &json!({}));
        for (items, text, tone) in [
            (
                json!([merged, running, failed]),
                "3 个 PR · 1 个失败",
                Some(Tone::Failed),
            ),
            (json!([merged, running, review]), "3 个 PR · 1 个在跑", None),
            (json!([merged, review]), "2 个 PR · 1 个等 review", None),
            (json!([merged, merged]), "2 个 PR · 都合并了", None),
            (
                json!([merged, closed]),
                "2 个 PR · 都合并或关闭了",
                Some(Tone::Muted),
            ),
        ] {
            assert_eq!(said(&items), Some((text.to_owned(), tone)));
        }
        assert_eq!(said(&json!([])), None);
    }

    #[test]
    fn a_pr_that_nobody_mends_is_no_finished_work() {
        let of = |items: Value| {
            Known::read(&json!({"trees": [{"rootId": "t_1", "items": items, "failed": []}]}))
                .deliveries()
                .remove("t_1")
                .unwrap_or_default()
        };
        let fine = pr(1, "OPEN", &json!({}));
        for (doing, red, mark) in [
            ("nobody", json!({"checks": "FAILURE"}), Delivery::Stuck),
            (
                "nobody",
                json!({"mergeable": "CONFLICTING"}),
                Delivery::Stuck,
            ),
            ("told", json!({"checks": "FAILURE"}), Delivery::Open),
            ("working", json!({"checks": "FAILURE"}), Delivery::Open),
            ("nobody", json!({"checks": "PENDING"}), Delivery::Open),
        ] {
            let mut p = pr(2, "OPEN", &red);
            p["doing"] = json!({"state": doing, "about": null});
            assert_eq!(of(json!([fine, p])), mark, "{doing} {red}");
        }
        let mut closed = pr(3, "CLOSED", &json!({"checks": "FAILURE"}));
        closed["doing"] = json!({"state": "none", "about": null});
        assert_eq!(of(json!([closed, fine])), Delivery::Open);
        assert_eq!(of(json!([closed])), Delivery::Over);
    }

    #[test]
    fn a_subtask_is_marked_by_its_own_prs_and_the_main_task_by_all() {
        let mut of_sub = pr(2, "OPEN", &json!({"checks": "FAILURE"}));
        of_sub["taskId"] = json!("t_2");
        of_sub["doing"] = json!({"state": "nobody", "about": "ci"});
        let mut merged = pr(3, "MERGED", &json!({}));
        merged["taskId"] = json!("t_3");
        let items = json!([pr(1, "OPEN", &json!({})), of_sub, merged]);
        let known =
            Known::read(&json!({"trees": [{"rootId": "t_1", "items": items, "failed": []}]}));
        let want = [("t_1", Delivery::Stuck), ("t_2", Delivery::Stuck)];
        assert_eq!(
            known.deliveries(),
            want.into_iter().map(|(t, d)| (t.to_owned(), d)).collect()
        );
    }

    #[test]
    fn finished_work_says_that_it_is_not_merged() {
        let (open, merged) = (pr(1, "OPEN", &json!({})), pr(2, "MERGED", &json!({})));
        let of = |items: Value| drawn(&items).unwrap().of_finished().said.map(|s| s.0);
        assert_eq!(of(json!([open])).as_deref(), Some("还没合并"));
        assert_eq!(of(json!([open, merged])).as_deref(), Some("1 个还没合并"));
        assert_eq!(of(json!([merged])), None);
        let mut red = pr(3, "OPEN", &json!({"checks": "FAILURE"}));
        red["doing"] = json!({"state": "nobody", "about": "ci"});
        assert_eq!(of(json!([red])).as_deref(), Some("CI 没过 · 没人在处理"));
    }

    #[test]
    fn work_is_open_until_every_pr_is_known_to_be_over() {
        let known = |items: Value, failed: Value| {
            Known::read(&json!({"trees": [{"rootId": "t_1", "items": items, "failed": failed}]}))
        };
        let open = |items: Value| known(items, json!([])).is_open("t_1");
        let not_in = |items: Value| !known(items, json!([])).deliveries().is_empty();
        let merged = pr(3, "MERGED", &json!({}));
        assert!(not_in(json!([merged, pr(1, "OPEN", &json!({}))])));
        assert!(!not_in(json!([merged, pr(1, "CLOSED", &json!({}))])));
        assert!(!not_in(json!([])));
        assert!(open(json!([pr(1, "OPEN", &json!({}))])));
        assert!(!open(json!([pr(1, "MERGED", &json!({}))])));
        // GitHub did not answer: that is not the same as merged.
        let mut unread = pr(2, "OPEN", &json!({}));
        unread["status"] = Value::Null;
        assert!(open(json!([unread])));
        assert!(!not_in(json!([unread])));
        unread["key"] = Value::Null;
        assert!(!open(json!([unread])));

        let none = json!([{"taskId": "t_1", "askId": "a_1", "step": "open", "branch": "b",
            "reason": "please run:  gh auth login"}]);
        let none = known(json!([]), none);
        assert!(none.is_open("t_1"));
        let line = none.line(&Data::default(), "t_1").unwrap();
        assert_eq!(line.text, "PR 没开成");
    }

    #[test]
    fn what_cannot_be_read_is_no_line() {
        for v in [
            json!(null),
            json!({"trees": [{"items": 3}]}),
            json!({"trees": 1}),
        ] {
            assert_eq!(Known::read(&v), Known::default());
        }
    }
}

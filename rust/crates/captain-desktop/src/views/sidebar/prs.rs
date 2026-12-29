//! What the line under a main task's title says of its PRs and its subtasks' (Luke picked it
//! 12/29): how many there are and the one thing about them that matters most. The words for a
//! single PR are the PR list's ([`crate::views::task::prs`]).

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use crate::store::model::Data;
use crate::ui::tone::Tone;
use crate::views::task::prs::{self, Act, Look, Prs, Row, Words};
use crate::{t, tf};

/// `5 PRs · 1 failed`, or `#88 · Checks running` for a single one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// None for finished work that got no PR, which the words say.
    pub which: Option<String>,
    pub said: Words,
}

impl Line {
    #[must_use]
    pub fn text(&self) -> String {
        match &self.which {
            Some(which) => format!("{which} · {}", self.said.0),
            None => self.said.0.clone(),
        }
    }
}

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

    /// A PR of it is open on GitHub, as last read. One that was closed, or that nobody can read,
    /// does not count: its task would never be over.
    #[must_use]
    pub fn not_in(&self, root: &str) -> bool {
        let open = |p: &prs::Pr| p.status.as_ref().is_some_and(|s| s.state == "OPEN");
        (self.0.get(root)).is_some_and(|p| p.items.iter().any(open))
    }
}

/// The most pressing first.
const URGENT: [Tone; 4] = [Tone::Failed, Tone::Waiting, Tone::Caution, Tone::Running];

fn line(rows: &[Row]) -> Option<Line> {
    let quiet = |r: &Row| (r.state.0.clone(), Tone::Muted);
    if let [one] = rows {
        let number = one.number.as_ref().map_or("PR".into(), |n| format!("#{n}"));
        let which = matches!(one.act, Act::Open(_)).then_some(number);
        let said = if one.ended() {
            quiet(one)
        } else {
            let (state, tone) = &one.state;
            let on_it = one.brief.map(|who| format!(" · {who}"));
            (format!("{state}{}", on_it.unwrap_or_default()), *tone)
        };
        return Some(Line { which, said });
    }
    let open: Vec<&Row> = rows.iter().filter(|r| !r.ended()).collect();
    let said = if open.is_empty() {
        let merged = rows.first()?.state.0.clone();
        let same = rows.iter().all(|r| r.state.0 == merged);
        let text = if same && rows[0].state.1 == Tone::Success {
            t!("都合并了", "all merged")
        } else {
            t!("都合并或关闭了", "all merged or closed")
        };
        (text.to_owned(), Tone::Muted)
    } else {
        most_pressing(&open)
    };
    let which = Some(tf!("{} 个 PR", "{} PRs", rows.len()));
    Some(Line { which, said })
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

    fn said(items: &Value) -> Option<(String, Tone)> {
        let known = Known::read(&json!({"trees": [{"rootId": "t_1", "items": items,
            "failed": []}]}));
        let line = known.line(&Data::default(), "t_1")?;
        Some((line.text(), line.said.1))
    }

    #[test]
    fn one_pr_says_its_number_and_where_it_stands() {
        let one = |state, about| said(&json!([pr(88, state, &about)])).unwrap();
        let running = one("OPEN", json!({"checks": "PENDING"}));
        assert_eq!(running, ("#88 · CI 在跑".into(), Tone::Running));
        let ready = one("OPEN", json!({"review": "APPROVED"}));
        assert_eq!(ready.0, "#88 · 已批准");
        // Over: nothing here asks to be looked at.
        assert_eq!(
            one("MERGED", json!({})),
            ("#88 · 已合并".into(), Tone::Muted)
        );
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
            assert_eq!(said(&json!([p])), Some((words.into(), tone)));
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
                Tone::Failed,
            ),
            (
                json!([merged, running, review]),
                "3 个 PR · 1 个在跑",
                Tone::Running,
            ),
            (
                json!([merged, review]),
                "2 个 PR · 1 个等 review",
                Tone::Muted,
            ),
            (json!([merged, merged]), "2 个 PR · 都合并了", Tone::Muted),
            (
                json!([merged, closed]),
                "2 个 PR · 都合并或关闭了",
                Tone::Muted,
            ),
        ] {
            assert_eq!(said(&items), Some((text.to_owned(), tone)));
        }
        assert_eq!(said(&json!([])), None);
    }

    #[test]
    fn work_is_open_until_every_pr_is_known_to_be_over() {
        let known = |items: Value, failed: Value| {
            Known::read(&json!({"trees": [{"rootId": "t_1", "items": items, "failed": failed}]}))
        };
        let open = |items: Value| known(items, json!([])).is_open("t_1");
        let not_in = |items: Value| known(items, json!([])).not_in("t_1");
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
        assert_eq!(line.text(), "PR 没开成");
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

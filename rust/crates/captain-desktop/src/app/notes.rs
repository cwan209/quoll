//! What is worth a system notification: a new "needs you" ask, a main task that finished or
//! failed; when one is settled, and where a click on it goes. Decided from store snapshots, so it
//! is platform-free and testable; the poster (`app::notify`) only acts on what this returns.

use std::collections::HashSet;

use super::routes::{Route, TaskTab};
use crate::store::model::{About, Ask, Data, Node, Run};
use crate::store::picks;
use crate::views::asks::card::card;
use crate::views::asks::quiet::plain;
use crate::views::status::{Status, live};
use crate::{t, tf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// Same tag replaces the earlier notification (`ask-<id>`, `task-<id>`). A click on it brings
    /// only this back ([`target`]).
    pub tag: String,
    pub title: String,
    pub body: String,
}

pub const ASK: &str = "ask-";
/// Several cards that came together.
const ASKS: &str = "asks";
const TASK: &str = "task-";
/// Several main tasks that finished.
const DONE: &str = "tasks";

/// What changed from `before` to `after` that may be worth a word.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// New cards that somebody's work stands still for.
    pub asks: Vec<String>,
    /// Main tasks that failed: nobody goes on with them.
    pub failed: Vec<Note>,
    /// Main tasks that finished.
    pub done: Vec<String>,
}

/// Nothing for the first load (the person did not miss those while the app was closed: the
/// needs-you count shows them).
#[must_use]
pub fn changes(before: &Data, after: &Data) -> Changes {
    let mut out = Changes::default();
    if !before.loaded || !after.loaded {
        return out;
    }
    // All of them: one a failed check's card told already is no news once that card is answered.
    // But a plan opens its review while it is still being checked: the news is that it is ready.
    let known: HashSet<&str> = before
        .all_asks()
        .filter(|a| !before.plan_not_ready(a))
        .map(|a| a.id.as_str())
        .collect();
    // One whose agent goes on meanwhile is no reason to break off what the person does.
    out.asks = (after.asks())
        .filter(|a| a.goes_on_with.is_none() && !known.contains(a.id.as_str()))
        .map(|a| a.id.clone())
        .collect();
    for n in after.top_level() {
        let was = before.node(&n.id).map(|b| b.display_state.as_str());
        if was.is_none_or(|w| w == n.display_state) {
            continue;
        }
        match n.display_state.as_str() {
            "done" => out.done.push(n.id.clone()),
            "failed" => out.failed.push(Note {
                tag: format!("{TASK}{}", n.id),
                title: tf!("失败：{}", "Failed: {}", n.title),
                body: String::new(),
            }),
            _ => {}
        }
    }
    out
}

/// The one note for the main tasks `ids` that finished, once nobody is at work any more.
#[must_use]
pub fn finished(d: &Data, ids: &[String]) -> Option<Note> {
    let done: Vec<&Node> = (d.top_level())
        .filter(|n| n.display_state == "done" && ids.contains(&n.id))
        .collect();
    let more = match done.as_slice() {
        [] => return None,
        [n] => {
            return Some(Note {
                tag: format!("{TASK}{}", n.id),
                title: tf!("完成：{}", "Done: {}", n.title),
                body: String::new(),
            });
        }
        more => more,
    };
    let waits = d.asks().any(|a| a.goes_on_with.is_none());
    let names: Vec<&str> = more.iter().take(3).map(|n| n.title.as_str()).collect();
    let mut body = names.join(t!("、", ", "));
    if more.len() > names.len() {
        body.push('…');
    }
    Some(Note {
        tag: DONE.to_owned(),
        title: if waits {
            tf!(
                "其余 {} 个任务都做完了",
                "The other {} tasks are done",
                more.len()
            )
        } else {
            tf!("{} 个任务都做完了", "All {} tasks are done", more.len())
        },
        body,
    })
}

/// Whether anybody is at work, or the next step starts without the person.
#[must_use]
pub fn at_work(d: &Data) -> bool {
    let agent = |r: &Run| r.task_id.is_some() && live(r) && r.at_work();
    let moves = |n: &Node| match Status::work(d, n) {
        Status::Verifying | Status::PlanCheck | Status::Preparing => true,
        // In line for a free place.
        Status::Todo => d.max_workers.is_some() && n.display_state == "ready",
        _ => false,
    };
    !(d.evals.is_empty() && d.between.is_empty())
        || d.runs.values().any(agent)
        || (d.nodes.iter()).any(|n| n.archived_at.is_none() && moves(n))
}

fn about(d: &Data, ask: &Ask) -> Note {
    let task = ask.task_id.as_deref().and_then(|t| d.node(t));
    if let Some(a) = d.lookout_of(&ask.id) {
        let (title, body) = crate::views::lookouts::cards::note(a);
        let tag = format!("{ASK}{}", ask.id);
        return Note { tag, title, body };
    }
    Note {
        tag: format!("{ASK}{}", ask.id),
        title: task.map_or_else(
            || t!("等你处理", "Needs you").to_owned(),
            |n| match ask.kind.as_str() {
                // Also each time its writer is done changing it: "needs you" did not say that the
                // new plan is there (Luke 12/24).
                "plan_review" => tf!("计划好了，等你看：{}", "Plan ready to review: {}", n.title),
                _ => tf!("等你处理：{}", "Needs you: {}", n.title),
            },
        ),
        body: if ask.kind == picks::KIND {
            t!("评测跑完了，等你选", "Eval done, waits for your pick").to_owned()
        } else {
            words(d, ask)
        },
    }
}

/// One note for those of `ids` that have a card now, and which they are. Several cards share a
/// note, and a click on it leads to the page of everything that waits.
#[must_use]
pub fn waiting(d: &Data, ids: &[String]) -> Option<(Note, Vec<String>)> {
    let cards: Vec<&Ask> = d.asks().filter(|a| ids.contains(&a.id)).collect();
    let covered = cards.iter().map(|a| a.id.clone()).collect();
    let note = match cards.as_slice() {
        [] => return None,
        [one] => about(d, one),
        more => {
            let said: Vec<String> = more.iter().take(2).map(|a| words(d, a)).collect();
            Note {
                tag: ASKS.to_owned(),
                title: tf!("{} 件事等你处理", "{} things need you", more.len()),
                body: said.join("\n"),
            }
        }
    };
    Some((note, covered))
}

/// The tags [`waiting`] may have used for what still waits.
#[must_use]
pub fn told_while_closed(d: &Data) -> Vec<String> {
    let each = d.all_asks().map(|a| format!("{ASK}{}", a.id));
    std::iter::once(ASKS.to_owned()).chain(each).collect()
}

/// The card's own words. The ask's text is often the daemon's English for agents, which names runs
/// by their ids (exploratory test 12/23).
#[must_use]
pub fn words(d: &Data, ask: &Ask) -> String {
    let card = card(d, ask);
    // The question itself, where the text begins with what it rests on. A notification shows stars
    // and backticks as they are.
    let asked = card.asked.as_ref().map(|a| a.question.clone());
    let said = asked.unwrap_or_else(|| card.body.join("\n"));
    let mut line = first_line(&plain(&said));
    if line.is_empty() {
        line = first_line(&card.command);
    }
    if line.is_empty() {
        return card.label.to_owned();
    }
    tf!("{}：{line}", "{}: {line}", card.label)
}

/// The tags of notifications whose ask is settled: they would wait in Notification Center for
/// nothing.
#[must_use]
pub fn settled(before: &Data, after: &Data) -> Vec<String> {
    if !after.loaded {
        return Vec::new();
    }
    let open: HashSet<&str> = after.all_asks().map(|a| a.id.as_str()).collect();
    let mut gone: Vec<String> = before
        .all_asks()
        .filter(|a| !open.contains(a.id.as_str()))
        .map(|a| format!("{ASK}{}", a.id))
        .collect();
    if open.is_empty() && !gone.is_empty() {
        gone.push(ASKS.to_owned());
    }
    gone
}

/// Where a click on the notification `tag` goes, as things are now. An ask that is settled or
/// belongs to no task: the page of everything that waits.
#[must_use]
pub fn target(tag: &str, d: &Data) -> Route {
    let page = |id: &str, tab| {
        let id = d.node(id)?.id.clone();
        Some(Route::Task { id, tab })
    };
    if tag == DONE {
        return Route::Home;
    }
    if let Some(id) = tag.strip_prefix(TASK) {
        return page(id, TaskTab::Result).unwrap_or_default();
    }
    let id = tag.strip_prefix(ASK).unwrap_or(tag);
    if let Some(About::Call(l, _) | About::Blind(l, _)) = d.lookout_of(id) {
        return Route::Lookout { id: l.id.clone() };
    }
    d.all_asks()
        .find(|a| a.id == id)
        .and_then(|a| {
            let tab = match a.kind.as_str() {
                "plan_review" => TaskTab::Plan,
                picks::KIND => TaskTab::Trial,
                _ => TaskTab::Work,
            };
            page(a.task_id.as_deref()?, tab)
        })
        .unwrap_or(Route::NeedsYou)
}

fn first_line(s: &str) -> String {
    let line = s
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let mut out: String = line.chars().take(140).collect();
    if line.chars().count() > 140 {
        out.push('…');
    }
    out
}

/// The Dock badge text: the needs-you count, nothing at zero.
#[must_use]
pub fn badge(data: &Data) -> Option<String> {
    let n = data.asks().count();
    (n > 0).then(|| n.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::{Ask, Node, Run};

    fn data(asks: &[&str], root_state: &str) -> Data {
        Data {
            nodes: vec![Node {
                id: "t".into(),
                title: "登录".into(),
                display_state: root_state.into(),
                ..Node::default()
            }],
            loose_asks: asks
                .iter()
                .map(|id| Ask {
                    id: (*id).into(),
                    task_id: Some("t".into()),
                    body: "\n允许运行 cargo test？\n详情".into(),
                    ..Ask::default()
                })
                .collect(),
            loaded: true,
            ..Data::default()
        }
    }

    fn ask_note(a: &Data, b: &Data) -> Note {
        waiting(b, &changes(a, b).asks).unwrap().0
    }

    #[test]
    fn a_question_that_holds_nobody_up_calls_nobody() {
        let a = data(&[], "running");
        let mut b = data(&["a1"], "running");
        b.loose_asks[0].goes_on_with = Some("不能".into());
        assert!(changes(&a, &b).asks.is_empty());
    }

    #[test]
    fn finished_tasks_share_a_note_that_names_them() {
        let mut d = data(&[], "done");
        for id in ["u", "v", "w"] {
            let mut n = d.nodes[0].clone();
            (n.id, n.title) = (id.into(), id.into());
            d.nodes.push(n);
        }
        let ids: Vec<String> = ["t", "u", "v", "w"].map(Into::into).into();
        let all = finished(&d, &ids).unwrap();
        assert_eq!(all.title, "4 个任务都做完了");
        assert_eq!(all.body, "登录、u、v…");
        assert_eq!(target(&all.tag, &d), Route::Home);
        // Taken up again meanwhile.
        d.nodes[3].display_state = "running".into();
        d.loose_asks = data(&["a1"], "").loose_asks;
        let rest = finished(&d, &ids).unwrap();
        assert_eq!(rest.title, "其余 3 个任务都做完了");
        assert_eq!(finished(&d, &["w".to_owned()]), None);
    }

    #[test]
    fn work_goes_on_while_an_agent_is_at_it_or_one_is_about_to_start() {
        let mut d = data(&["a1"], "running");
        let mut run = Run {
            task_id: Some("t".into()),
            role: "worker".into(),
            state: "working".into(),
            ..Run::default()
        };
        d.runs.insert("r".into(), run.clone());
        assert!(at_work(&d));
        // It waits for the person's answer.
        run.agent_status = Some("blocked".into());
        d.runs.insert("r".into(), run);
        assert!(!at_work(&d));
        d.runs.clear();
        d.nodes[0].display_state = "ready".into();
        assert!(!at_work(&d), "nothing starts by itself");
        d.max_workers = Some(4);
        assert!(at_work(&d));
        d.nodes[0].display_state = "done".into();
        assert!(!at_work(&d));
    }

    #[test]
    fn new_asks_and_finished_main_tasks_notify_once() {
        let a = data(&["a1"], "running");
        let b = data(&["a1", "a2"], "done");
        let new = changes(&a, &b);
        let note = ask_note(&a, &b);
        assert_eq!(note.title, "等你处理：登录");
        assert!(note.body.ends_with("：允许运行 cargo test？"), "{note:?}");
        assert_eq!(note.tag, "ask-a2");
        assert_eq!(finished(&b, &new.done).unwrap().title, "完成：登录");
        assert_eq!(changes(&b, &b), Changes::default());
        assert_eq!(changes(&Data::default(), &b), Changes::default());
        let failed = changes(&a, &data(&[], "failed")).failed;
        assert_eq!(failed[0].title, "失败：登录");
        assert_eq!(badge(&b).as_deref(), Some("2"));
        assert_eq!(badge(&data(&[], "done")), None);
    }

    #[test]
    fn a_card_of_the_daemons_own_reads_as_on_screen() {
        let a = data(&[], "running");
        let mut b = data(&["a1"], "running");
        b.loose_asks[0].kind = "question".into();
        b.loose_asks[0].body = "A message could not be delivered safely yet (the agent's terminal \
            has a question): 先看这个"
            .into();
        let said = ask_note(&a, &b).body;
        assert!(said.starts_with("消息没送到："), "{said}");
        assert!(!said.contains("delivered"), "{said}");
    }

    #[test]
    fn a_note_says_the_question_and_no_marks() {
        let a = data(&[], "running");
        let mut b = data(&["a1"], "running");
        b.loose_asks[0].kind = "question".into();
        b.loose_asks[0].body = "两个测试没过。\n\n**改 `docs/a.md` 还是改测试？**".into();
        let said = ask_note(&a, &b).body;
        assert!(said.ends_with("：改 docs/a.md 还是改测试？"), "{said}");
    }

    #[test]
    fn a_plan_review_is_told_once_the_plan_is_ready() {
        let a = data(&[], "draft");
        let mut checking = data(&["a1"], "draft");
        checking.loose_asks[0].kind = "plan_review".into();
        let ready = checking.clone();
        let check = Run {
            task_id: Some("t".into()),
            purpose: Some("plan_check".into()),
            ..Run::default()
        };
        checking.runs.insert("r".into(), check);
        assert!(changes(&a, &checking).asks.is_empty());
        assert_eq!(changes(&checking, &ready).asks, ["a1"]);
        assert!(changes(&ready, &ready).asks.is_empty());
    }

    #[test]
    fn cards_of_the_time_the_app_was_closed_share_a_note() {
        let mut d = data(&["a1", "a2", "a3"], "running");
        let ids = |ids: &[&str]| ids.iter().map(|i| (*i).to_owned()).collect::<Vec<_>>();
        let (one, covered) = waiting(&d, &ids(&["a2", "gone"])).unwrap();
        assert_eq!((one.tag.as_str(), covered), ("ask-a2", ids(&["a2"])));
        assert_eq!(one.title, "等你处理：登录");
        let (all, covered) = waiting(&d, &ids(&["a1", "a2", "a3"])).unwrap();
        assert_eq!(all.title, "3 件事等你处理");
        assert_eq!(all.body.lines().count(), 2, "{all:?}");
        assert_eq!(covered.len(), 3);
        assert_eq!(target(&all.tag, &d), Route::NeedsYou);
        assert_eq!(told_while_closed(&d).len(), 4);
        d.loose_asks.clear();
        assert_eq!(waiting(&d, &ids(&["a1"])), None);
    }

    #[test]
    fn a_click_goes_to_what_the_notification_is_about() {
        let mut d = data(&["a1", "a2", "a3"], "done");
        d.loose_asks[1].kind = "plan_review".into();
        d.loose_asks[2].task_id = None;
        let to = |tab| Route::Task {
            id: "t".into(),
            tab,
        };
        assert_eq!(target("ask-a1", &d), to(TaskTab::Work));
        assert_eq!(target("ask-a2", &d), to(TaskTab::Plan));
        assert_eq!(target("ask-a3", &d), Route::NeedsYou);
        assert_eq!(target("ask-gone", &d), Route::NeedsYou);
        assert_eq!(target("task-t", &d), to(TaskTab::Result));
        assert_eq!(target("task-gone", &d), Route::Home);
    }

    #[test]
    fn a_settled_ask_takes_its_notification_back() {
        let (a, b) = (data(&["a1", "a2"], "running"), data(&["a2"], "running"));
        assert_eq!(settled(&a, &b), ["ask-a1"]);
        assert_eq!(settled(&b, &data(&[], "running")), ["ask-a2", "asks"]);
        assert!(settled(&a, &Data::default()).is_empty(), "only cut off");
    }
}

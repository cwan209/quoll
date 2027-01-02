//! What happened while the person was not at Quoll: what they have to decide, what is done, what still
//! runs (Luke picked it in the chat, right over the input box, 1/2). Coming back, they had to put this
//! together from the chat, the cards and the sidebar. Read from the store, so that no model has to say it.

use std::collections::{BTreeSet, HashSet};

use serde_json::Value;

use super::chat::{Line, Who};
use super::marks::{bare, given};
use crate::app::notes;
use crate::store::model::{Ask, Data, Node, unix_seconds};
use crate::tf;
use crate::views::asks::verdict::clip;
use crate::views::sidebar::rollup::Rollup;
use crate::views::standing::standing;
use crate::views::status::{Status, done_of};

/// Lines of one kind that are spelled out; the rest is a number.
pub const SPELLED_OUT: usize = 3;
/// The person's own words, to find back into what they were at.
const QUOTE: usize = 40;

/// From when to when, in seconds since 1970.
pub type Span = (i64, i64);

/// A task and what is said of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// The ask's id, or the task's.
    pub id: String,
    pub title: String,
    pub words: String,
}

/// The three lines. Made anew with each change of the store: an answered question is gone from it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct News {
    pub to_decide: Vec<About>,
    pub done: Vec<About>,
    pub going: Vec<About>,
}

fn within(at: Option<&String>, (from, to): Span) -> bool {
    let at = at.and_then(|t| unix_seconds(t));
    at.is_some_and(|at| (from..=to).contains(&at))
}

fn stands_still(a: &Ask) -> bool {
    a.goes_on_with.is_none()
}

/// The main tasks that finished in `span`, without those the person has opened since.
pub fn finished(d: &Data, span: Span, seen: &dyn Fn(&str) -> bool) -> BTreeSet<String> {
    (d.top_level())
        .filter(|n| n.display_state == "done" && within(n.updated_at.as_ref(), span))
        .filter(|n| !seen(&n.id))
        .map(|n| n.id.clone())
        .collect()
}

/// Whether a question came in `span` that work stands still for and that is still open.
#[must_use]
pub fn was_asked(d: &Data, span: Span) -> bool {
    (d.asks().filter(|a| stands_still(a))).any(|a| within(a.created_at.as_ref(), span))
}

/// What there is to say, `done` being what [`finished`] found. None when nothing waits and nothing is
/// done: that something still runs is no news.
#[must_use]
pub fn news(d: &Data, (_, to): Span, done: &BTreeSet<String>) -> Option<News> {
    let about = |n: &Node, words: String| About {
        id: n.id.clone(),
        title: n.title.clone(),
        words,
    };
    // Also what waited before they left: it still does.
    let waits = d.asks().filter(|a| stands_still(a)).filter(|a| {
        let at = a.created_at.as_ref().and_then(|t| unix_seconds(t));
        at.is_none_or(|at| at <= to)
    });
    let to_decide = waits.map(|a| {
        let task = a.task_id.as_deref().and_then(|t| d.node(t));
        About {
            id: a.id.clone(),
            title: task.map(|n| n.title.clone()).unwrap_or_default(),
            words: notes::words(d, a),
        }
    });
    let below = Rollup::new(d);
    let going = d.top_level().filter_map(|n| {
        let status = below.kept(d, n);
        let runs = matches!(
            status,
            Status::Running
                | Status::Verifying
                | Status::PlanCheck
                | Status::Planning
                | Status::Preparing
        );
        let count = done_of(d, n);
        let at = below.at(n).filter(|_| status == Status::Running);
        let words = match at {
            Some((at, _)) => match count {
                Some((done, of)) => format!("{} · {done}/{of}", at.title),
                None => at.title.clone(),
            },
            None => standing(d, n, status, below.doing(n, status), count).unwrap_or_default(),
        };
        runs.then(|| about(n, words))
    });
    let finished = d
        .top_level()
        .filter(|n| done.contains(&n.id) && n.display_state == "done");
    let news = News {
        to_decide: to_decide.collect(),
        done: finished.map(|n| about(n, String::new())).collect(),
        going: going.collect(),
    };
    (!(news.to_decide.is_empty() && news.done.is_empty())).then_some(news)
}

/// `42 分钟`, `3 小时 5 分钟`, `2 天`.
#[must_use]
pub fn how_long((from, to): Span) -> String {
    let m = (to - from).max(0) / 60;
    match (m / 1440, m / 60, m % 60) {
        (0, 0, m) => tf!("{m} 分钟", "{m} min"),
        (0, h, 0) => tf!("{h} 小时", "{h} h"),
        (0, h, m) => tf!("{h} 小时 {m} 分钟", "{h} h {m} min"),
        (days, _, _) => tf!("{days} 天", "{days} days"),
    }
}

/// The last thing the person said before they left, short; a 👍 alone says nothing.
#[must_use]
pub fn last_words<'a>(
    lines: impl DoubleEndedIterator<Item = &'a Line>,
    (from, _): Span,
) -> Option<String> {
    let said = lines.rev().find(|l| {
        let before = l.at.is_some_and(|at| at <= from);
        l.who == Who::You && before && bare(&l.text).is_none() && given(&l.text).is_none()
    })?;
    let words = said.text.lines().filter(|l| !l.starts_with('>'));
    let first = words.map(str::trim).find(|l| !l.is_empty())?;
    Some(clip(first, QUOTE).0)
}

/// The turns in which Quoll was told that a task is done: what it said then, these lines say again.
#[must_use]
pub fn told_done(history: &Value) -> HashSet<String> {
    let rows = history["items"].as_array().into_iter().flatten();
    rows.filter(|r| r["kind"] == "user_text" && r["origin"] == "agent")
        .filter(|r| {
            r["body"]
                .as_str()
                .is_some_and(|b| b.contains(" is now done "))
        })
        .filter_map(|r| r["turnId"].as_str().map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::chat::Sent;
    use super::*;

    const SPAN: Span = (1_000, 4_000);

    fn iso(at: i64) -> String {
        jiff::Timestamp::from_second(at).unwrap().to_string()
    }

    fn node(id: &str, state: &str, at: i64) -> Node {
        Node {
            id: id.into(),
            title: format!("T{id}"),
            display_state: state.into(),
            updated_at: Some(iso(at)),
            ..Node::default()
        }
    }

    fn ask(id: &str, task: &str, at: i64) -> Ask {
        Ask {
            id: id.into(),
            task_id: Some(task.into()),
            kind: "question".into(),
            state: "open".into(),
            route_to: "user".into(),
            body: "Which one?".into(),
            created_at: Some(iso(at)),
            ..Ask::default()
        }
    }

    fn data(nodes: Vec<Node>, asks: Vec<Ask>) -> Data {
        Data {
            nodes,
            loose_asks: asks,
            loaded: true,
            ..Data::default()
        }
    }

    #[test]
    fn it_says_what_finished_while_the_person_was_away_and_was_not_opened() {
        let nodes = vec![
            node("a", "done", 2_000),
            node("b", "done", 500),
            node("c", "done", 3_000),
            node("e", "running", 3_000),
        ];
        let d = data(nodes, Vec::new());
        let done = finished(&d, SPAN, &|id| id == "c");
        assert_eq!(done.iter().collect::<Vec<_>>(), ["a"]);
        let got = news(&d, SPAN, &done).unwrap();
        assert_eq!(got.done[0].title, "Ta");
        assert_eq!(got.going[0].title, "Te");
        // That something runs is no news.
        assert_eq!(news(&d, SPAN, &BTreeSet::new()), None);
    }

    #[test]
    fn an_older_question_is_named_but_is_not_what_brings_the_lines_up() {
        let nodes = vec![node("a", "running", 2_000)];
        let mut d = data(nodes, vec![ask("k1", "a", 500)]);
        assert!(!was_asked(&d, SPAN));
        assert_eq!(news(&d, SPAN, &BTreeSet::new()).unwrap().to_decide.len(), 1);
        d.loose_asks.push(ask("k2", "a", 2_000));
        assert!(was_asked(&d, SPAN));
        // Its work goes on meanwhile.
        d.loose_asks[1].goes_on_with = Some("yes".into());
        assert!(!was_asked(&d, SPAN));
        assert_eq!(news(&d, SPAN, &BTreeSet::new()).unwrap().to_decide.len(), 1);
    }

    #[test]
    fn the_time_reads_as_a_person_says_it() {
        let long = |m: i64| how_long((0, m * 60));
        assert_eq!(long(42), "42 分钟");
        assert_eq!(long(120), "2 小时");
        assert_eq!(long(185), "3 小时 5 分钟");
        assert_eq!(long(3 * 1440 + 5), "3 天");
    }

    #[test]
    fn the_last_words_are_the_persons_own_from_before() {
        let line = |who, text: &str, at| Line {
            id: String::new(),
            who,
            text: text.into(),
            at: Some(at),
            sent: Sent::Plain,
            turn: String::new(),
        };
        let all = [
            line(Who::You, "> Quoll: 图\n\n退课的钱退回券上", 900),
            line(Who::You, "👍", 950),
            line(Who::Captain, "好", 960),
            line(Who::You, "我回来了", 4_000),
        ];
        assert_eq!(
            last_words(all.iter(), SPAN).as_deref(),
            Some("退课的钱退回券上")
        );
        assert_eq!(last_words(all[1..].iter(), SPAN), None);
    }
}

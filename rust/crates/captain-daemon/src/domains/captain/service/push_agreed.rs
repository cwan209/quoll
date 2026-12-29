//! The person's plain yes, right after Quoll asked in the chat whether to push one thing
//! (`pr_words/push_yes.rs`), and which thing that was.

use captain_core::{
    Ask, AskListParams, AskState, CaptainMessage, CaptainMessageKind, Core, Origin,
};
use captain_protocol::CaptainError;
use captain_protocol::ran::Ran;

use super::open_told::names;
use super::pr::{FRESH_MS, squeezed};
use super::pr_agreed::is_read;
use super::pr_order::spoken;
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{asks_to_push, is_clear_yes, only_question};
use crate::run_control::short_id;

/// How far back the chat may name what "it" is.
const LOOK_BACK: usize = 12;

/// Something that can be pushed, by one of its names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Named {
    pub name: String,
    pub id: String,
    /// Part of what is asked about: a report on a task speaks of its subtasks too.
    pub part: bool,
}

/// What a yes is looked for in.
pub(super) struct Look<'a> {
    pub items: &'a [CaptainMessage],
    /// The cards that wait for the person.
    pub open: &'a [Ask],
    pub all: &'a [Named],
    /// The id of what is to be pushed.
    pub id: &'a str,
    pub new_pr: bool,
}

/// Whether `text` names something, and neither `id` nor a part of it.
pub(super) fn names_only_others(text: &str, all: &[Named], id: &str) -> bool {
    let hits = found(text, all).0;
    !hits.is_empty() && !hits.iter().any(|n| n.part || n.id == id)
}

/// What `text` names, and `text` without those names. The longest first: a title may hold another.
fn found<'a>(text: &str, all: &'a [Named]) -> (Vec<&'a Named>, String) {
    let mut left = text.to_lowercase();
    let mut sorted: Vec<&Named> = all.iter().filter(|n| !n.name.trim().is_empty()).collect();
    sorted.sort_by_key(|n| std::cmp::Reverse(n.name.len()));
    let mut hits: Vec<&Named> = Vec::new();
    for n in sorted {
        let name = n.name.to_lowercase();
        // Two tasks with one title: either may be meant.
        let twin = hits.iter().any(|h| h.name.to_lowercase() == name);
        if twin {
            hits.push(n);
        } else if names(&left, &name) {
            left = left.replace(&name, " ");
            hits.push(n);
        }
    }
    (hits, left)
}

pub(super) fn agreed(l: &Look<'_>, words: &str, now_ms: i64) -> bool {
    yes_to(l, words, now_ms).is_some()
}

fn yes_to(l: &Look<'_>, words: &str, now_ms: i64) -> Option<()> {
    let at = l.items.iter().rposition(|m| spoken(m, l.items))?;
    let said = &l.items[at];
    let fresh = now_ms - ms_from_iso(&said.created_at)? <= FRESH_MS;
    if !fresh || !squeezed(&said.body).contains(&squeezed(words)) || !is_clear_yes(&said.body) {
        return None;
    }
    // Whatever the person saw or did last before it.
    let seen = |m: &CaptainMessage| {
        let ran = m.origin == Origin::System && Ran::read(&m.body).is_some();
        ran || spoken(m, l.items) || is_read(m, l.items)
    };
    let asked_at = l.items[..at].iter().rposition(seen)?;
    let asked = &l.items[asked_at];
    let between = |a: &Ask| a.created_at > asked.created_at && a.created_at <= said.created_at;
    if asked.kind != CaptainMessageKind::AssistantText || l.open.iter().any(between) {
        return None;
    }
    let question = only_question(&asked.body)?;
    let (hits, left) = found(&question, l.all);
    // A branch that nobody here knows: `fix/login`.
    let unknown = left
        .split('`')
        .skip(1)
        .step_by(2)
        .any(|code| code.contains('/'));
    if unknown || !asks_to_push(&left, l.new_pr) {
        return None;
    }
    if !hits.is_empty() {
        return hits.iter().all(|n| n.id == l.id).then_some(());
    }
    // "Shall I push it?": what was named last.
    let before = l.items[..=asked_at].iter().rev().take(LOOK_BACK);
    let last = before
        .map(|m| found(&m.body, l.all).0)
        .find(|hits| !hits.is_empty())?;
    let this = last.iter().any(|n| n.id == l.id);
    (this && last.iter().all(|n| n.id == l.id || n.part)).then_some(())
}

/// The cards that wait for the person.
pub(super) fn waiting(c: &Core) -> Result<Vec<Ask>, CaptainError> {
    c.ask_all(&AskListParams {
        state: Some(AskState::Open),
        route_to: Some("user".into()),
        ..AskListParams::default()
    })
}

/// Every task by its title, its short id and its branch; those below `id` as parts of it.
pub(super) fn tasks(c: &Core, id: &str) -> Result<Vec<Named>, CaptainError> {
    let nodes = c.task_nodes()?;
    let below = |task: &str| {
        let mut at = nodes.get(task).and_then(|n| n.task.parent_id.as_deref());
        while let Some(up) = at {
            if up == id {
                return true;
            }
            at = nodes.get(up).and_then(|n| n.task.parent_id.as_deref());
        }
        false
    };
    let named = |name: String, task: &str| Named {
        name,
        id: task.to_owned(),
        part: below(task),
    };
    let mut all = Vec::new();
    for n in nodes.values() {
        all.push(named(n.task.title.clone(), &n.task.id));
        all.push(named(short_id(&n.task.id), &n.task.id));
    }
    for w in c.worktrees_all()? {
        all.push(named(w.branch, &w.task_id));
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(minute: u32, body: &str, origin: Origin) -> CaptainMessage {
        let kind = match origin {
            Origin::User | Origin::System => CaptainMessageKind::UserText,
            _ => CaptainMessageKind::AssistantText,
        };
        CaptainMessage {
            id: format!("m_{minute}"),
            run_id: "r_1".into(),
            turn_id: format!("t_{minute}"),
            kind,
            body: body.to_owned(),
            origin,
            ok: None,
            created_at: format!("2026-12-29T04:{minute:02}:00.000Z"),
        }
    }

    fn told(rows: &[(&str, Origin)], open: &[Ask], words: &str) -> bool {
        let named = |name: &str, id: &str, part: bool| Named {
            name: name.into(),
            id: id.into(),
            part,
        };
        let all = [
            named("Sort the list", "a", false),
            named("quoll/sort-the-list", "a", false),
            named("Write the sort", "a1", true),
            named("Sort the list and merge pages", "b", false),
        ];
        let rows: Vec<CaptainMessage> = (1..).zip(rows).map(|(i, r)| row(i, r.0, r.1)).collect();
        let look = Look {
            items: &rows,
            open,
            all: &all,
            id: "a",
            new_pr: false,
        };
        agreed(
            &look,
            words,
            ms_from_iso("2026-12-29T04:30:00.000Z").unwrap(),
        )
    }

    const ASK: &str = "Do you want me to push it and open a draft PR?";

    #[test]
    fn a_yes_right_after_the_question() {
        let said = Origin::CaptainSay;
        let yes = ("looks good", Origin::User);
        let q = |text: &str| told(&[(text, said), yes], &[], "looks good");
        assert!(q("Shall I push \"Sort the list\"?"));
        assert!(q("Shall I push `quoll/sort-the-list` and open a draft PR?"));
        assert!(q(&format!(
            "Sort the list is done: Write the sort too. {ASK}"
        )));
        let news = ("Task \"Sort the list\" is done", Origin::System);
        assert!(told(&[news, (ASK, said), yes], &[], "looks good"));
        assert!(!q(ASK), "nothing says what it is");
        assert!(!q("Shall I push \"Sort the list and merge pages\"?"));
        assert!(!q("Sort the list is done. Shall I push `fix/login`?"));
        assert!(!q(
            "Shall I push Sort the list and Sort the list and merge pages?"
        ));
        assert!(!q("Sort the list is done."));
        assert!(!q("Shall I push Sort the list? Is the order right?"));
        assert!(!told(
            &[("Shall I push Sort the list?", said), yes],
            &[],
            "push it"
        ));
        let but = ("looks good, but wait for Rosa", Origin::User);
        assert!(!told(
            &[("Shall I push Sort the list?", said), but],
            &[],
            "looks good"
        ));
    }

    #[test]
    fn not_when_something_came_in_between() {
        let q = ("Shall I push Sort the list?", Origin::CaptainSay);
        let yes = ("looks good", Origin::User);
        let ran = Ran {
            command: "ls".into(),
            exit_code: Some(0),
            output: String::new(),
        };
        let ran = ran.message();
        for between in [
            ("The other one is ready to look at.", Origin::CaptainSay),
            ("what is in it", Origin::User),
            (ran.as_str(), Origin::System),
        ] {
            assert!(!told(&[q, between, yes], &[], "looks good"), "{between:?}");
        }
    }
}

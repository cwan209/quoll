//! Whether the person told Quoll to push a task's branch and open its PR (`task.openPr` from the chat
//! agent). It rests on their own message or on their answer to a card about that task; what the agent
//! says about them does not count.

use captain_core::{Ask, CaptainMessage, Core, Task};
use captain_protocol::CaptainError;

use super::pr::{FRESH_MS, squeezed};
use super::pr_green::since;
use super::pr_order::{row_of, spoken};
use super::push_agreed::{Look, agreed, tasks, waiting};
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{says_push, stops_push};
use crate::run_control::short_id;

/// How many of the person's newest messages can hold the order.
pub(super) const NEWEST: usize = 5;

/// Why nothing the person said sends `task` out, `None` when their `words` do.
pub(in crate::domains) fn not_told_to_push(
    c: &Core,
    task: &Task,
    words: &str,
    now_ms: i64,
) -> Result<Option<&'static str>, CaptainError> {
    let (items, cards) = since(c)?;
    let no = refusal(&items, &cards, task, words, now_ms);
    if no.is_none() || words.trim().is_empty() {
        return Ok(no);
    }
    let look = Look {
        items: &items,
        open: &waiting(c)?,
        all: &tasks(c, &task.id)?,
        id: &task.id,
        new_pr: false,
    };
    Ok(no.filter(|_| !agreed(&look, words, now_ms)))
}

fn refusal(
    items: &[CaptainMessage],
    cards: &[Ask],
    task: &Task,
    words: &str,
    now_ms: i64,
) -> Option<&'static str> {
    let words = squeezed(words);
    let fresh = |at: &str| ms_from_iso(at).is_some_and(|t| now_ms - t <= FRESH_MS);
    if words.is_empty() {
        return Some("--words is missing: the person's words that say so, copied");
    }
    // The row of an answer has Quoll's question in it.
    let typed: Vec<&CaptainMessage> = (items.iter())
        .filter(|m| spoken(m, items) && !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id))))
        .collect();
    let about = |a: &Ask| {
        a.task_id.as_ref() == Some(&task.id)
            || a.body.contains(&task.title)
            || a.body.contains(short_id(&task.id).as_str())
    };
    let answers: Vec<(&str, &str)> = (cards.iter())
        .filter(|a| a.closed_by.as_deref() == Some("user") && about(a))
        .filter_map(|a| Some((a.answered_at.as_deref()?, a.answer.as_deref()?)))
        .collect();
    let messages = typed.iter().rev().take(NEWEST);
    let said: Vec<(&str, &str)> = messages
        .map(|m| (m.created_at.as_str(), m.body.as_str()))
        .chain(answers.iter().copied())
        .filter(|(at, text)| fresh(at) && squeezed(text).contains(&words))
        .collect();
    if said.is_empty() {
        return Some("the person did not say this lately");
    }
    let Some((at, _)) = (said.into_iter().filter(|(_, t)| says_push(t))).max() else {
        return Some("these words do not plainly say to push it or open its PR now");
    };
    let later = (typed
        .iter()
        .map(|m| (m.created_at.as_str(), m.body.as_str())))
    .chain(answers.iter().copied())
    .any(|(t, text)| t > at && stops_push(text));
    later.then_some("the person said something against it afterwards")
}

#[cfg(test)]
mod tests {
    use captain_core::{CaptainMessageKind, Origin};
    use serde_json::json;

    use super::*;
    use crate::testkit::{create, runtime_with, store};

    fn row(minute: u32, body: &str, origin: Origin) -> CaptainMessage {
        CaptainMessage {
            id: format!("m_{minute}"),
            run_id: "r_1".into(),
            turn_id: format!("t_{minute}"),
            kind: CaptainMessageKind::UserText,
            body: body.to_owned(),
            origin,
            ok: None,
            created_at: format!("2026-12-28T04:{minute:02}:00.000Z"),
        }
    }

    #[test]
    fn only_the_persons_newest_plain_words_push() {
        let dir = tempfile::tempdir().unwrap();
        let st = store(&runtime_with(dir.path(), &[]));
        let task = create(&st, json!({"title": "Connection stalls"}));
        let now = ms_from_iso("2026-12-28T04:30:00.000Z").unwrap();
        let look = |rows: &[CaptainMessage], words: &str, now: i64| {
            refusal(rows, &[], &task, words, now).unwrap_or("told")
        };
        let no = row(1, "don't push that yet", Origin::User);
        let yes = row(2, "I meant you can still push", Origin::User);
        let both = [no.clone(), yes.clone()];
        assert_eq!(look(&both, "you can still push", now), "told");
        assert!(look(&both, "", now).contains("--words is missing"));
        assert!(look(&both, "push it now", now).contains("did not say"));
        assert!(look(&both, "push that", now).contains("do not plainly say"));
        let hours = 3 * 60 * 60 * 1000;
        assert!(look(&both, "you can still push", now + hours).contains("lately"));
        let held = [yes, row(3, "wait, let me look first", Origin::User)];
        assert!(look(&held, "you can still push", now).contains("against it"));
        let agent = [row(2, "you can still push", Origin::Agent)];
        assert!(look(&agent, "you can still push", now).contains("did not say"));
    }

    #[test]
    fn a_click_counts_for_the_task_its_card_names() {
        let dir = tempfile::tempdir().unwrap();
        let st = store(&runtime_with(dir.path(), &[]));
        let task = create(&st, json!({"title": "Connection stalls"}));
        let now = ms_from_iso("2026-12-28T04:30:00.000Z").unwrap();
        let card = |body: &str| -> Ask {
            let p =
                serde_json::from_value(json!({"body": body, "options": ["Push it", "Leave it"]}));
            let made = st.command_as("captain", |c, ctx| c.ask_create(ctx, &p.unwrap()));
            let mut ask = made.unwrap().ask;
            ask.answer = Some("Push it".into());
            ask.answered_at = Some("2026-12-28T04:20:00.000Z".into());
            ask.closed_by = Some("user".into());
            ask
        };
        let look = |a: Ask| refusal(&[], &[a], &task, "Push it", now);
        assert_eq!(
            look(card("Push \"Connection stalls\" and open its PR?")),
            None
        );
        assert!(look(card("Push \"Login page\" and open its PR?")).is_some());
    }
}

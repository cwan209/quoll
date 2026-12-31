//! What the person and Quoll said in the chat, line by line, for a small model to read
//! (`push_second_look.rs`).

use captain_core::{Ask, CaptainMessage, CaptainMessageKind, Origin};

use super::pr::{row_of, spoken};

/// On 419 made-up chats (12/27) haiku took 8 for an order that were none, this one 0.
pub(super) const MODEL: &str = "sonnet";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Line {
    /// The message or the card; `None` where Quoll speaks.
    pub source: Option<String>,
    pub at: String,
    pub text: String,
}

/// What the person and Quoll said, oldest first. The row of a click has only a piece of its question:
/// the card is there instead.
pub(super) fn lines(items: &[CaptainMessage], cards: &[Ask]) -> Vec<Line> {
    let rows = told_rows(items, items.len()).into_iter();
    let rows = rows.filter(|m| !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id))));
    let mut all: Vec<Line> = rows
        .map(|m| Line {
            source: spoken(m, items).then(|| m.id.clone()),
            at: m.created_at.clone(),
            text: m.body.clone(),
        })
        .collect();
    let first = all.first().map_or(String::new(), |l| l.at.clone());
    for a in cards
        .iter()
        .filter(|a| a.closed_by.as_deref() == Some("user"))
    {
        let (Some(answer), Some(at)) = (&a.answer, &a.answered_at) else {
            continue;
        };
        if *at < first {
            continue;
        }
        for (source, text) in [(None, &a.body), (Some(a.id.clone()), answer)] {
            all.push(Line {
                source,
                at: at.clone(),
                text: text.clone(),
            });
        }
    }
    // Stable: a question stays before its answer.
    all.sort_by(|a, b| a.at.cmp(&b.at));
    all
}

fn told_rows(items: &[CaptainMessage], end: usize) -> Vec<&CaptainMessage> {
    let before = items.iter().take(end).enumerate();
    let texts = before.filter(|(i, m)| match m.kind {
        CaptainMessageKind::UserText => matches!(m.origin, Origin::User | Origin::CaptainSay),
        CaptainMessageKind::AssistantText => {
            matches!(m.origin, Origin::User | Origin::CaptainSay) || answers_them(items, *i)
        }
        _ => false,
    });
    texts.map(|(_, m)| m).collect()
}

/// Whether the text at `at` belongs to the turn of a notice into which the person wrote: that turn
/// answers them too. "还开着哪些？" got its list of four PRs so, and "都合了吧" merged one of them (real
/// Claude, 12/26). News nobody asked for is not what they answer.
fn answers_them(items: &[CaptainMessage], at: usize) -> bool {
    let Some(turn) = items.get(at).map(|m| m.turn_id.as_str()) else {
        return false;
    };
    let mut since = items.iter().take(at).skip_while(|m| m.turn_id != turn);
    since.any(|m| spoken(m, items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use CaptainMessageKind::{AssistantText, UserText};

    fn row(turn: &str, origin: Origin, kind: CaptainMessageKind, body: &str) -> CaptainMessage {
        CaptainMessage {
            id: format!("m_{body}"),
            run_id: "r_1".into(),
            turn_id: turn.into(),
            origin,
            kind,
            body: body.into(),
            ok: None,
            created_at: "2026-12-26T15:38:57.724Z".into(),
        }
    }

    #[test]
    fn the_answer_in_the_turn_of_a_notice_was_read() {
        let asked = [
            row("1", Origin::Agent, UserText, "task done"),
            row("2", Origin::User, UserText, "which are open?"),
            row("1", Origin::Agent, AssistantText, "these four"),
            row("3", Origin::User, UserText, "merge them all"),
        ];
        let told = |rows: &[CaptainMessage]| {
            let told = told_rows(rows, 3).into_iter();
            told.map(|m| m.body.clone()).collect::<Vec<_>>()
        };
        assert_eq!(told(&asked), ["which are open?", "these four"]);
        // Written before the notice came: its turn says nothing to them.
        let news = [
            row("2", Origin::User, UserText, "thanks"),
            row("1", Origin::Agent, UserText, "task done"),
            row("1", Origin::Agent, AssistantText, "a new one is open"),
        ];
        assert_eq!(told(&news), ["thanks"]);
    }
}

//! Whether the person told Quoll to send the PR at an address out for review (`captain.readyPr`), in their
//! own message or on a card about that PR. What the agent says about them does not count.

use captain_core::{Ask, CaptainMessage, Core};
use captain_protocol::CaptainError;

use super::lately::LASTS_MS;
use super::pr::squeezed;
use super::pr_changed::of_this_one;
use super::pr_green::since;
use super::pr_order::{row_of, spoken};
use super::pr_told::told_rows;
use super::push_told::{as_read, unclear};
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{
    is_about, is_clear_yes, keeps_in, says_send_out, stops_send_out, urls,
};

const NEWEST: usize = 20;

/// Why nothing the person said sends the PR at `url` out, `None` when their `words` do. `read`: the words in
/// which a model found the order.
pub(in crate::domains) fn not_told_to_send(
    c: &Core,
    url: &str,
    words: &str,
    now_ms: i64,
    read: Option<&str>,
) -> Result<Option<&'static str>, CaptainError> {
    let (items, cards) = since(c)?;
    let items = of_this_one(c, items, url)?;
    Ok(refusal(&items, &cards, url, words, now_ms, read))
}

/// Whether the chat spoke of the PR at `url` last, and of no other beside it, before the row `at`.
fn is_the_one(items: &[CaptainMessage], at: usize, url: &str) -> bool {
    let rows = told_rows(items, at);
    let named = |m: &&&CaptainMessage| !urls(&m.body).is_empty() || is_about(&m.body, url);
    let last = rows.iter().rev().find(named);
    last.is_some_and(|m| urls(&m.body).iter().all(|u| u == url))
}

fn refusal(
    items: &[CaptainMessage],
    cards: &[Ask],
    url: &str,
    words: &str,
    now_ms: i64,
    read: Option<&str>,
) -> Option<&'static str> {
    let words = squeezed(words);
    if words.is_empty() {
        return Some("--words is missing: the person's words that say so, copied");
    }
    let fresh = |at: &str| ms_from_iso(at).is_some_and(|t| now_ms - t <= LASTS_MS);
    // The row of an answer has Quoll's question in it.
    let is_answer = |m: &CaptainMessage| cards.iter().any(|a| m.body.starts_with(&row_of(&a.id)));
    let typed: Vec<(usize, &CaptainMessage)> = (items.iter().enumerate())
        .filter(|(_, m)| spoken(m, items) && !is_answer(m))
        .collect();
    let answers: Vec<(&str, &str)> = (cards.iter())
        .filter(|a| a.closed_by.as_deref() == Some("user") && is_about(&a.body, url))
        .filter_map(|a| Some((a.answered_at.as_deref()?, a.answer.as_deref()?)))
        .collect();
    let order = |at: &str, text: &str| fresh(at) && squeezed(text).contains(&words);
    let mut said: Vec<(&str, &str)> = (typed.iter().rev().take(NEWEST))
        .map(|(_, m)| (m.created_at.as_str(), m.body.as_str()))
        .collect();
    said.extend(&answers);
    said.retain(|(at, text)| order(at, text));
    if said.is_empty() {
        return Some("the person did not say this lately");
    }
    let plain = said.iter().copied().filter(|(at, t)| {
        says_send_out(t, url)
            // The card asks about this PR and nothing else.
            || answers.contains(&(at, t)) && is_clear_yes(t) && one_question(cards, at, url)
    });
    let found = plain.max().or_else(|| as_read(&said, read));
    let Some((at, text)) = found.filter(|(_, t)| !keeps_in(t, url)) else {
        return Some(unclear(&said));
    };
    let on_card = answers.contains(&(at, text));
    if !on_card && !is_about(text, url) {
        let row = typed.iter().find(|(_, m)| m.created_at == at);
        if !row.is_some_and(|(i, _)| is_the_one(items, *i, url)) {
            return Some("they did not say which PR, and it is not clear that they mean this one");
        }
    }
    let later = typed
        .iter()
        .map(|(_, m)| (m.created_at.as_str(), m.body.as_str()));
    let mut later = later.chain(answers.iter().copied());
    later
        .any(|(t, text)| t > at && stops_send_out(text, url))
        .then_some("the person said something against it afterwards")
}

/// Whether the card answered at `at` asks to send out the PR at `url`.
fn one_question(cards: &[Ask], at: &str, url: &str) -> bool {
    let card = cards.iter().find(|a| a.answered_at.as_deref() == Some(at));
    card.is_some_and(|a| {
        let question = a.body.replace(['?', '？'], ".");
        urls(&a.body).iter().all(|u| u == url) && says_send_out(&question, url)
    })
}

#[cfg(test)]
mod tests {
    use captain_core::{CaptainMessageKind, Origin};

    use super::*;

    const URL: &str = "https://github.com/acme/app/pull/9811";

    fn row(minute: u32, body: &str, origin: Origin) -> CaptainMessage {
        CaptainMessage {
            id: format!("m_{minute}"),
            run_id: "r_1".into(),
            turn_id: format!("t_{minute}"),
            kind: if origin == Origin::CaptainSay {
                CaptainMessageKind::AssistantText
            } else {
                CaptainMessageKind::UserText
            },
            body: body.to_owned(),
            origin,
            ok: None,
            created_at: format!("2026-12-31T04:{minute:02}:00.000Z"),
        }
    }

    fn look(rows: &[CaptainMessage], words: &str) -> &'static str {
        let now = ms_from_iso("2026-12-31T08:30:00.000Z").unwrap();
        refusal(rows, &[], URL, words, now, None).unwrap_or("told")
    }

    #[test]
    fn only_their_own_words_about_this_pr_send_it_out() {
        let order = row(1, "fix 9811, then send it for review", Origin::User);
        let words = "send it for review";
        assert_eq!(look(std::slice::from_ref(&order), words), "told");
        assert!(look(std::slice::from_ref(&order), "").contains("--words"));
        assert!(look(std::slice::from_ref(&order), "mark it ready").contains("did not say"));
        let agent = row(1, "fix 9811, then send it for review", Origin::Agent);
        assert!(look(&[agent], words).contains("did not say"));
        let held = [order.clone(), row(2, "9811 先放着", Origin::User)];
        assert!(look(&held, words).contains("against it"));
        let other = [order, row(2, "9812 先别发", Origin::User)];
        assert_eq!(look(&other, words), "told");
        let days = ms_from_iso("2027-01-02T04:30:00.000Z").unwrap();
        let old = refusal(&other, &[], URL, words, days, None);
        assert!(old.unwrap().contains("lately"));
    }

    #[test]
    fn a_pr_they_do_not_name_is_the_one_just_spoken_of() {
        let said = row(5, "send it for review", Origin::User);
        let look = |before: &str| {
            let rows = [row(4, before, Origin::CaptainSay), said.clone()];
            look(&rows, "send it for review")
        };
        assert_eq!(look(&format!("[#9811]({URL}) is done")), "told");
        for unclear in [
            format!("[#9811]({URL}) and https://github.com/acme/app/pull/9812 are done"),
            "https://github.com/acme/app/pull/9812 is done".to_owned(),
            "All done".to_owned(),
        ] {
            assert!(look(&unclear).contains("which PR"), "{unclear}");
        }
    }
}

//! Which message or card of the person orders what `captain.pr` is asked to do (`pr.rs`).

use std::collections::{BTreeMap, BTreeSet};

use captain_core::{Ask, CaptainMessage, CaptainMessageKind, Origin};

use super::pr::{DONE, FRESH_MS, PrOrder, squeezed};
use super::pr_told::told;
use super::pr_waits::{is_free, typed, waits};
use super::recall::is_recalled;
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{
    Action, Said, card_refusal, holds_up, is_a_choice_to_close, is_named, is_of_others, is_the_yes,
    is_the_yes_to_close, refusal, speaks_of_merging, takes_back, undoes,
};
use crate::run_control::short_id;

/// How many of the person's newest messages can hold the order.
const NEWEST: usize = 5;

/// What is open where the PR is, and the titles it goes by.
pub(super) type Names = (BTreeMap<String, String>, BTreeMap<String, String>);

fn is_choice(card: &Ask, answer: &str) -> bool {
    card.options.iter().any(|o| o.trim() == answer.trim())
}

/// Whether `answer` is the one choice of the card that says yes to `p`, in whichever words Quoll put it.
fn is_clicked(card: &Ask, answer: &str, p: &PrOrder, text: Option<&str>) -> bool {
    let (question, options) = (&card.body, &card.options);
    match p.action {
        Action::Comment => text.is_some_and(|t| is_the_yes(question, options, answer, &p.url, t)),
        Action::Close => {
            is_the_yes_to_close(question, options, answer, &p.url)
                || is_a_choice_to_close(question, options, answer, &p.url)
        }
        _ => false,
    }
}

/// How the row of an answer to the card with the id `card` begins in the chat.
pub(super) fn row_of(card: &str) -> String {
    format!("Answer to your question {}:", short_id(card))
}

pub(super) fn spoken(m: &CaptainMessage, items: &[CaptainMessage]) -> bool {
    m.origin == Origin::User && m.kind == CaptainMessageKind::UserText && !is_recalled(items, &m.id)
}

/// Whether `p` was carried out before for the message or card `id`.
pub(super) fn is_used(items: &[CaptainMessage], p: &PrOrder, id: &str) -> bool {
    let row = format!("{DONE}{} {} {id}", p.action.name(), p.url);
    items
        .iter()
        .any(|m| m.kind == CaptainMessageKind::Event && m.body == row)
}

/// The message or card that orders `p`, or why nothing does. `open`: the open PRs of its
/// repository, empty where GitHub was not asked. `titles`: what else the person may call them.
/// `own`: Quoll's PRs, and whether Quoll has seen PRs of this repository only.
pub(super) fn order(
    items: &[CaptainMessage],
    cards: &[Ask],
    p: &PrOrder,
    now_ms: i64,
    (open, titles): (&BTreeMap<String, String>, &BTreeMap<String, String>),
    (own, alone): (&BTreeSet<String>, bool),
) -> Result<String, String> {
    let words = squeezed(&p.words);
    let fresh = |at: &str| ms_from_iso(at).is_some_and(|t| now_ms - t <= FRESH_MS);
    let text = p.text.as_deref();
    // Of the newest words that have it: an older card with the same choice gave its reason for a click
    // that something else held up, and Quoll asked about that (real Claude, 12/26).
    let mut why = ("", "the person did not say this lately".to_owned());
    let said: Vec<(usize, &CaptainMessage)> = items
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, m)| spoken(m, items))
        .take(NEWEST)
        .collect();
    // The person's click on a card also stands in the chat, a moment later and with the question
    // around it, which is no plain order: the card is judged below, by the answer alone. One about
    // other PRs says nothing of this one, unless they typed more than a choice: "Merge" for #1 held
    // up the rest (real Claude, 12/25).
    let of_card = |m: &CaptainMessage| {
        cards.iter().any(|a| {
            let answer = a.answer.as_deref().unwrap_or_default();
            let of_others = || {
                is_of_others(&a.body, &p.url)
                    && (is_choice(a, answer) || !takes_back(answer, p.action))
            };
            // A card that asks about no PR at all neither: "add a table of contents?" answered right
            // after a click on "Merge" undid that click (real Claude, 12/25).
            let of_none = || {
                ![a.body.as_str(), answer]
                    .iter()
                    .any(|t| speaks_of_merging(t) || t.contains("/pull/"))
                    && !holds_up(answer)
            };
            m.body.starts_with(&row_of(&a.id))
                && (is_named(&a.body, &p.url) || of_others() || of_none())
        })
    };
    let held_since = |at: &str| {
        // Every later message, not only the newest: a "wait" does not wear off.
        let message = items
            .iter()
            .filter(|m| spoken(m, items) && m.created_at.as_str() > at && !of_card(m))
            .any(|m| undoes(&m.body, p.action, &p.url));
        let card = cards.iter().any(|a| {
            let later = a.answered_at.as_deref().is_some_and(|t| t > at);
            let answer = a.answer.as_deref().unwrap_or_default();
            later && is_named(&a.body, &p.url) && takes_back(answer, p.action)
        });
        message || card
    };
    let allowed = |id: &str, at: &str, no: Option<String>| {
        no.or_else(|| {
            held_since(at).then(|| "the person said something against it afterwards".to_owned())
        })
        .or_else(|| {
            is_used(items, p, id).then(|| "this was already done for these words".to_owned())
        })
    };
    let typed = typed(items, cards, now_ms);
    for (i, m) in &said {
        if words.is_empty() || !squeezed(&m.body).contains(&words) || !fresh(&m.created_at) {
            continue;
        }
        // The row of a click has the question in it too: its reason hid the one of the card.
        if cards.iter().any(|a| m.body.starts_with(&row_of(&a.id))) {
            continue;
        }
        let said = Said {
            words: &m.body,
            before: told(items, *i),
            mine: items
                .iter()
                .take(*i)
                .filter(|m| spoken(m, items))
                .map(|m| m.body.as_str())
                .collect(),
            answers: answers(items, *i),
            open: with_done(items, &open.keys().cloned().collect(), &m.id),
            own: own.clone(),
            alone,
            titles: titles.clone(),
        };
        let no = refusal(&said, p.action, &p.url, text)
            .filter(|_| !is_free(&said, &m.created_at, &typed, p));
        match allowed(&m.id, &m.created_at, no) {
            None => return Ok(m.id.clone()),
            Some(no) if m.created_at.as_str() > why.0 => why = (&m.created_at, no),
            Some(_) => {}
        }
    }
    for a in cards {
        let (Some(answer), Some(at)) = (&a.answer, &a.answered_at) else {
            continue;
        };
        let theirs = a.closed_by.as_deref() == Some("user") && fresh(at);
        if !theirs || !squeezed(answer).contains(&words) {
            continue;
        }
        let clicked = is_clicked(a, answer, p, text);
        let no = card_refusal(&a.body, answer, p.action, &p.url, text).filter(|_| !clicked);
        let no = no.or_else(|| waits(a, answer, &typed, p));
        match allowed(&a.id, at, no) {
            None => return Ok(a.id.clone()),
            Some(no) if at.as_str() > why.0 => why = (at, no),
            Some(_) => {}
        }
    }
    Err(why.1)
}

/// What Quoll wrote before the row `end`, each with how many of the person's messages came before it.
/// Its answer to them has the origin of a notice when one turn answered both (real Claude, 12/25).
fn answers(items: &[CaptainMessage], end: usize) -> Vec<(usize, &str)> {
    let mut mine = 0;
    let mut found = Vec::new();
    for m in items.iter().take(end) {
        if spoken(m, items) {
            mine += 1;
        } else if m.kind == CaptainMessageKind::AssistantText {
            found.push((mine, m.body.as_str()));
        }
    }
    found
}

/// `open` and the PRs already done for the message `id`: the second of "those three" is still one of
/// three after the first was merged, and the next PR to open is not the one they meant.
fn with_done(items: &[CaptainMessage], open: &BTreeSet<String>, id: &str) -> BTreeSet<String> {
    if open.is_empty() {
        return BTreeSet::new();
    }
    let done = items
        .iter()
        .filter(|m| m.kind == CaptainMessageKind::Event)
        .filter_map(|m| m.body.strip_prefix(DONE)?.strip_suffix(id))
        .filter_map(|row| Some(row.trim().split_once(' ')?.1.to_owned()));
    done.chain(open.iter().cloned()).collect()
}

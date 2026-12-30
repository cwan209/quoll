//! An order to merge a PR once its checks have passed, carried out when they have.

use std::sync::LazyLock;
use std::time::Duration;

use captain_core::{Ask, AskListParams, AskState, CaptainMessage, CaptainMessageKind};
use captain_protocol::CaptainError;
use regex::Regex;

use super::Captain;
use super::pr::{Given, PrOrder, Seen, conflict, row_of, spoken, squeezed};
use super::pr_agreed::is_read;
use super::pr_green::since;
use super::pr_red::{ask_first, knew_it_failed, wants_it_as_it_is};
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{
    Action, asks_about_checks, asks_for_later, corrected, is_same_too, once_passed,
    speaks_of_checks, speaks_of_merging,
};
use crate::domains::sources::pr_checks::last_seen;
use crate::domains::sources::pr_status::pr_key_of;

/// How long to wait for a source's first look at a PR.
const LOOKS: usize = 20;
const BETWEEN: Duration = Duration::from_millis(400);

/// An order as it reads once the checks have passed.
pub(super) struct After {
    pub order: PrOrder,
    /// The message or the card that has the condition, and its words.
    pub source: String,
    pub said: String,
    /// When they said it.
    pub at: i64,
}

/// Whether the person was asked about "now": the condition of the card is what they passed over.
static AT_ONCE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)现在|马上|立刻|仍|还是|照样|\b(?:now|anyway|right away|all the same)\b").ok()
});

/// Whether they say outright not to wait for the checks. Not "直接合": that is "without asking me".
static NO_WAIT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(?:不用|不必|不要|别|不)\s*(?:再)?(?:等|管)(?:它|他|了|着)?\s*(?:们)?(?:的)?\s*(?:检查|测试|ci|跑完|绿|过)?|(?:没过|没跑完|红着?|挂了?).{0,4}也\s*(?:行|可以|合|没事)|先合(?:了|进去)?再(?:说|看)|跳过|",
        r"\b(?:without waiting|(?:don['’]?t|do not|no need to) wait|immediately|skip|regardless|even if)\b",
    ))
    .ok()
});

/// Whether what they wrote at `source`, a message or one of `cards`, says to merge while the checks run.
fn says_now(items: &[CaptainMessage], cards: &[Ask], source: &str) -> bool {
    let card = cards.iter().find(|a| a.id == source);
    let words = match card {
        Some(a) => a.answer.as_deref(),
        None => (items.iter().find(|m| m.id == source)).map(|m| m.body.as_str()),
    };
    // Whatever cannot be read here does not hold a merge up.
    let has = |re: &LazyLock<Option<Regex>>| {
        words.is_none_or(|w| re.as_ref().is_none_or(|re| re.is_match(w)))
    };
    has(&AT_ONCE) || has(&NO_WAIT)
}

/// The words of `card`, which the person answered with a plain yes, when it asks about a merge
/// after the checks: "检查过了就合并 #2，好吗？".
pub(super) fn waits_for_checks(card: &Ask) -> Option<String> {
    let answer = card.answer.as_deref().unwrap_or_default();
    let at_once = AT_ONCE.as_ref().is_none_or(|re| re.is_match(answer));
    (!at_once && asks_for_later(&card.body)).then(|| answer.to_owned())
}

/// Whether the card `a` of Quoll's was before the person when they wrote at `at`.
pub(super) fn is_there(a: &Ask, at: &str) -> bool {
    a.author == "captain"
        && a.created_at.as_str() < at
        && (a.state == AskState::Open || a.answered_at.as_deref().is_some_and(|t| t > at))
}

/// The person's words `source`, a message or one of `cards`, when Quoll asked right before whether to merge the
/// PR at `url` after its checks, and they do not say to do it now.
fn asked_after_checks(
    items: &[CaptainMessage],
    cards: &[Ask],
    source: &str,
    url: &str,
) -> Option<String> {
    let (asked, words) = if let Some(card) = cards.iter().find(|a| a.id == source) {
        (asks_about_checks(&card.body, url), card.answer.as_deref()?)
    } else {
        let at = items.iter().position(|m| m.id == source)?;
        // All since they last wrote: asked with `capi captain say`, the turn ends with a text of its own
        // below the question, and the merge did not wait (black-box suite, 12/29).
        let mut before = (items[..at].iter().rev()).take_while(|m| !spoken(m, items));
        let asked = before.any(|m| is_read(m, items) && asks_about_checks(&m.body, url));
        // Asked on a card, answered in the chat: merged 39 s before the checks were through (real Claude, 12/29).
        let on_card =
            |a: &Ask| is_there(a, &items[at].created_at) && asks_about_checks(&a.body, url);
        (asked || cards.iter().any(on_card), items[at].body.as_str())
    };
    let at_once = AT_ONCE.as_ref().is_none_or(|re| re.is_match(words));
    (!at_once && asked).then(|| words.to_owned())
}

/// Whether the message `source` comes right after a question of Quoll's with something about checks beside it, and
/// does not say to do it now.
fn answers_talk_of_checks(items: &[CaptainMessage], source: &str) -> bool {
    let Some(at) = items.iter().position(|m| m.id == source) else {
        return false;
    };
    let mut before = (items[..at].iter().rev()).take_while(|m| !spoken(m, items));
    AT_ONCE
        .as_ref()
        .is_some_and(|re| !re.is_match(&items[at].body))
        && before
            .any(|m| m.body.contains(['?', '？']) && is_read(m, items) && speaks_of_checks(&m.body))
}

/// Whether they say themselves that the number was wrong.
static WRONG: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)错|不对|不是|我(?:说|指|要合)的|抱歉|不好意思|\b(?:oops|sorry|wrong|typo|meant?)\b",
    )
    .ok()
});

/// Whether Quoll asks something in `m` that is not what to merge.
fn asks_else(m: &CaptainMessage) -> bool {
    let sentences = m.body.split_inclusive(['。', '！', '!', '\n', '?', '？']);
    m.kind == CaptainMessageKind::AssistantText
        && sentences
            .filter(|s| s.ends_with(['?', '？']))
            .filter_map(|s| s.rsplit(". ").next())
            .any(|s| !speaks_of_merging(s))
}

/// `p` as the order it is when it rests on a message that only corrects the number of the one before
/// ("打错了，是 #7") or gives another PR the same ("#38 也一样"). That message then reads so in `items` too.
pub(super) fn as_corrected(items: &mut [CaptainMessage], p: &PrOrder) -> Option<PrOrder> {
    let words = squeezed(&p.words);
    if p.action != Action::Merge || words.is_empty() {
        return None;
    }
    let mut spoken = (0..items.len()).rev().filter(|i| spoken(&items[*i], items));
    let at = spoken.find(|i| squeezed(&items[*i].body).contains(&words))?;
    // "#38 也一样", "#39 也一样": both repeat the order before them.
    let before = spoken.find(|i| !is_same_too(&items[*i].body))?;
    let order = corrected(&items[before].body, &items[at].body)?;
    // "#7", said to "which PR changed the button?", is an answer.
    let said_wrong = WRONG
        .as_ref()
        .is_some_and(|re| re.is_match(&items[at].body));
    if !said_wrong && items[before..at].iter().any(asks_else) {
        return None;
    }
    items[at].body.clone_from(&order);
    Some(PrOrder {
        url: p.url.clone(),
        action: p.action,
        words: order,
        text: None,
    })
}

/// `p` without the condition, which is also taken out of `items` or `cards`, where the person said
/// it; `None` when what `p` rests on has none.
pub(super) fn after_checks(
    items: &mut [CaptainMessage],
    cards: &mut [Ask],
    p: &PrOrder,
) -> Option<After> {
    let words = squeezed(&p.words);
    if p.action != Action::Merge || words.is_empty() {
        return None;
    }
    let has = |text: &str| squeezed(text).contains(&words);
    // The row of an answer has the question in it too: the card is read below.
    let typed = |m: &CaptainMessage| {
        spoken(m, items)
            && has(&m.body)
            && !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id)))
    };
    let message = items.iter().rposition(typed);
    let card = (cards.iter().enumerate())
        .filter(|(_, a)| a.closed_by.as_deref() == Some("user"))
        .filter(|(_, a)| a.answer.as_deref().is_some_and(has))
        .max_by(|(_, a), (_, b)| a.answered_at.cmp(&b.answered_at))
        .map(|(i, _)| i);
    let newer = match (message, card) {
        (Some(m), Some(c)) => cards[c].answered_at.as_deref() > Some(items[m].created_at.as_str()),
        _ => message.is_none(),
    };
    let (source, at, text) = if newer {
        let a = &mut cards[card?];
        let at = a.answered_at.as_deref().and_then(ms_from_iso);
        (a.id.clone(), at, a.answer.as_mut()?)
    } else {
        let m = &mut items[message?];
        (m.id.clone(), ms_from_iso(&m.created_at), &mut m.body)
    };
    let plain = once_passed(text)?;
    let said = std::mem::replace(text, plain.clone());
    let order = PrOrder {
        url: p.url.clone(),
        action: p.action,
        words: plain,
        text: None,
    };
    Some(After {
        order,
        source,
        said,
        at: at.unwrap_or_default(),
    })
}

impl Captain {
    /// Has `given` wait for the checks when they still run, unless it says to merge now: after
    /// a plain "都合了吧" two PRs were merged 32 and 15 s before their checks were through (real Claude, 12/29).
    /// Checks that had failed before the order hold it up until the person knows (`pr_red.rs`).
    pub(super) async fn wait_as_asked(
        &self,
        p: &PrOrder,
        given: &mut Given,
        seen: &Seen,
    ) -> Result<(), CaptainError> {
        let url = p.url.as_str();
        if given.condition.is_some() || given.as_told.is_some() {
            return Ok(());
        }
        let key = pr_key_of(url).unwrap_or_default();
        let checks = self.store.query(|c| last_seen(c, &key))?;
        // No source had read a PR opened 8 s before the order yet, and it was merged while its checks ran (real
        // Claude, 12/30).
        let now = seen.checks().map(str::to_owned);
        let checks = now.or_else(|| checks.and_then(|s| s.checks));
        let Some(checks) = checks.filter(|c| c != "SUCCESS") else {
            return Ok(());
        };
        let (items, _) = self.store.query(since)?;
        let cards = self.store.query(|c| {
            c.ask_all(&AskListParams {
                route_to: Some("user".into()),
                ..AskListParams::default()
            })
        })?;
        let failed = ["FAILURE", "ERROR"].contains(&checks.as_str());
        if failed && wants_it_as_it_is(&items, &given.source, url) {
            return Ok(());
        }
        given.condition = asked_after_checks(&items, &cards, &given.source, url);
        // There is no end to the ways to ask it: a model reads what the patterns do not know.
        if given.condition.is_none()
            && !failed
            && self.rt.config.flag("CAPTAIN_MERGE_READER")
            && answers_talk_of_checks(&items, &given.source)
        {
            match self.read_anew(p, true).await {
                Ok(read) => given.condition = read.and_then(|g| g.condition),
                Err(e) => tracing::warn!(url, error = %e, "no model read whether a merge waits"),
            }
        }
        // One that waited and then saw them fail is not merged after all.
        let waits = !failed || self.merge_green.waits(url, &given.source);
        if given.condition.is_some() || says_now(&items, &cards, &given.source) {
            return Ok(());
        }
        if waits {
            given.condition = Some(p.words.clone());
        } else if seen.state == "OPEN" && !knew_it_failed(&items, &cards, &given.source, url) {
            return Err(ask_first(url, seen).await);
        }
        Ok(())
    }

    /// Waits a little for the first look of a source at the new PR at `url`, which is on its way: only one that
    /// is read brings the news that its checks have passed.
    pub(super) async fn first_read(&self, url: &str) -> Result<(), CaptainError> {
        let key = pr_key_of(url).unwrap_or_default();
        for _ in 0..LOOKS {
            if self.store.query(|c| last_seen(c, &key))?.is_some() {
                break;
            }
            tokio::time::sleep(BETWEEN).await;
        }
        Ok(())
    }

    /// Refuses while the checks of the commit that `seen` has as its newest have not passed.
    pub(super) fn passed_as_asked(&self, url: &str, seen: &Seen) -> Result<(), CaptainError> {
        let key = pr_key_of(url).unwrap_or_default();
        let status = self.store.query(|c| last_seen(c, &key))?;
        let is_read = status.is_some();
        // One seen before the last push says nothing about what would be merged.
        let checks = status
            .filter(|s| s.head_sha == seen.head_ref_oid)
            .and_then(|s| s.checks);
        let what = match checks.as_deref() {
            Some("SUCCESS") => return Ok(()),
            Some("FAILURE" | "ERROR") => "one has failed",
            _ => "they have not yet, as far as Quoll has seen",
        };
        // One that no source reads brings no news.
        let then = if is_read {
            "You get a message as soon as they have: run this again then, with the same --words. Do not ask the person, and promise nothing more. When they did not speak of the checks, say in one line that these still run and that it is merged by itself once they have passed"
        } else {
            "Run this again when they have. Do not ask the person"
        };
        Err(conflict(format!(
            "Not done: the person wants this merged once its checks have passed, and {what}."
        ))
        .with_hint(then.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const URL: &str = "https://github.com/acme/app/pull/2";

    fn card(body: &str, answer: &str) -> Ask {
        serde_json::from_value(json!({
            "id": "a_1", "author": "captain", "kind": "question", "body": body,
            "routeTo": "user", "state": "answered", "answer": answer, "closedBy": "user",
            "createdAt": "2026-12-26T01:00:00Z", "answeredAt": "2026-12-26T01:01:00Z",
        }))
        .unwrap()
    }

    #[test]
    fn who_does_not_want_to_wait() {
        let now = |words: &str| says_now(&[], &[card("合并 #2？", words)], "a_1");
        for words in [
            "现在就合",
            "合了吧，不用等检查",
            "别等了，合吧",
            "不管检查，合",
            "没过也合",
            "merge it, don't wait for the checks",
            "merge now",
        ] {
            assert!(now(words), "{words}");
        }
        for words in [
            "合了吧",
            "都合了吧",
            "直接合",
            "先合 #2，再合 #3",
            "合了吧，不用再问我",
            "merge it",
        ] {
            assert!(!now(words), "{words}");
        }
        assert!(says_now(&[], &[], "m_9"));
    }

    #[test]
    fn a_number_that_answers_a_question_is_no_order() {
        let says = |id: &str, by: &str, kind: &str, body: &str| -> CaptainMessage {
            serde_json::from_value(json!({
                "id": id, "runId": "r_1", "turnId": id, "origin": by, "kind": kind, "body": body,
                "createdAt": "2026-12-26T01:00:00Z",
            }))
            .unwrap()
        };
        let read = |asked: &str, later: &str| {
            let mut items = [
                says("m_1", "user", "user_text", "合并 #3"),
                says("m_2", "user", "assistant_text", asked),
                says("m_3", "user", "user_text", later),
            ];
            let p = PrOrder {
                url: URL.into(),
                action: Action::Merge,
                words: later.into(),
                text: None,
            };
            as_corrected(&mut items, &p).is_some()
        };
        assert!(!read("#3 合好了。按钮是哪个 PR 改的？", "#7"));
        assert!(!read("Merged #3. Which PR changed the button?", "#7"));
        assert!(read("#3 合好了。按钮是哪个 PR 改的？", "打错了，是 #7"));
        assert!(read("#3 有冲突。要合并哪一个？", "#7"));
        assert!(read("好，正在合并 #3。", "#7"));
        assert!(read("好，正在合并 #3。", "#7 也一样"));
        assert!(!read("#3 的标题改了。#7 的标题也要改吗？", "#7 也一样"));
    }

    #[test]
    fn what_ends_the_turn_does_not_hide_the_question() {
        let says = |id: &str, by: &str, kind: &str, body: &str| -> CaptainMessage {
            serde_json::from_value(json!({
                "id": id, "runId": "r_1", "turnId": "t_1", "origin": by, "kind": kind, "body": body,
                "createdAt": "2026-12-26T01:00:00Z",
            }))
            .unwrap()
        };
        let waits = |between: CaptainMessage, yes: &str| {
            let items = [
                says("m_1", "user", "user_text", "#2 做完了吗"),
                says(
                    "m_2",
                    "captain_say",
                    "assistant_text",
                    "做完了。#2 检查过了也合并吗？",
                ),
                between,
                says("m_4", "user", "user_text", yes),
            ];
            asked_after_checks(&items, &[], "m_4", URL).is_some()
        };
        let ends = || says("m_3", "user", "assistant_text", "问过了，等你一句话。");
        assert!(waits(ends(), "好，合吧"));
        assert!(!waits(ends(), "现在就合吧"));
        // They went on to something else.
        let other = says("m_3", "user", "user_text", "首页的标题改一下");
        assert!(!waits(other, "好，合吧"));
    }

    #[test]
    fn a_question_on_a_card_may_be_answered_in_the_chat() {
        let yes: CaptainMessage = serde_json::from_value(json!({
            "id": "m_1", "runId": "r_1", "turnId": "t_1", "origin": "user", "kind": "user_text",
            "body": "嗯，2 也合", "createdAt": "2026-12-26T01:00:30Z",
        }))
        .unwrap();
        let waits =
            |a: Ask| asked_after_checks(std::slice::from_ref(&yes), &[a], "m_1", URL).is_some();
        let body = "珠子店的 #2 检查通过后就合并吗？检查还在跑。";
        // Closed after their words, or open still.
        assert!(waits(card(body, "")));
        let open = |body: &str| Ask {
            state: AskState::Open,
            answered_at: None,
            ..card(body, "")
        };
        assert!(waits(open(body)));
        assert!(!waits(open("合并珠子店的 #2 吗？")));
        assert!(!waits(open("珠子店的 #3 检查通过后就合并吗？")));
        // Over before they wrote, or made after it.
        assert!(!waits(Ask {
            answered_at: Some("2026-12-26T01:00:10Z".into()),
            ..card(body, "")
        }));
        assert!(!waits(Ask {
            created_at: "2026-12-26T01:00:40Z".into(),
            ..open(body)
        }));
    }

    #[test]
    fn a_choice_on_a_card_can_have_the_condition() {
        let p = PrOrder {
            url: URL.into(),
            action: Action::Merge,
            words: "检查通过后合并 #2".into(),
            text: None,
        };
        let mut cards = [card(&format!("合并 {URL} 吗？"), "检查通过后合并 #2")];
        let after = after_checks(&mut [], &mut cards, &p).unwrap();
        assert_eq!(
            (after.source.as_str(), &*after.said),
            ("a_1", "检查通过后合并 #2")
        );
        assert_eq!(cards[0].answer.as_ref(), Some(&after.order.words));
        assert!(!after.order.words.contains("检查"));
        let mut plain = [card(&format!("合并 {URL} 吗？"), "合并 #2")];
        assert!(after_checks(&mut [], &mut plain, &p).is_none());
    }

    #[test]
    fn a_yes_to_a_card_with_the_condition_waits_too() {
        let waits = |body: &str, answer: &str| waits_for_checks(&card(body, answer)).is_some();
        assert!(waits(
            "#2 检查过了就合并？\nhttps://github.com/acme/app/pull/2",
            "合并"
        ));
        assert!(!waits("#2 检查过了就合并？", "现在就合并"));
        assert!(!waits("合并 #2？", "合并"));
    }
}

//! "19 20 是我自己弄着玩的 关了吧" is an order to close two PRs, and says more than a pattern knows: a card asked each
//! time (real Claude, 12/28 and 12/29, 4 of 4). A small model reads such words, as it does for a merge
//! (`pr_second_look.rs`). A PR that was closed can be opened again. The daemon itself looks that the words
//! are the person's, are of today, name the PR, and that nothing they wrote since speaks of it.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use captain_core::{Ask, CaptainMessage};
use captain_protocol::CaptainError;
use regex::Regex;

use super::Captain;
use super::pr::{FRESH_MS, Given, PrOrder, is_used, row_of, spoken, squeezed};
use super::pr_agreed::shown_before;
use super::pr_green::since;
use super::pr_second_look::{Open, bare, has_twin};
use super::push_second_look::{Going, Rules};
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{forbids_push, speaks_of, urls};
use crate::domains::sources::pr_checks::sees_only;

static CLOSE: Rules = Rules {
    system: "You check whether a person told an assistant to close a pull request. You answer with JSON only.",
    text: include_str!("pr_close_look.md"),
};

/// An outright "don't close it" is no matter for a model.
static NOT_CLOSED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:别|不要|不用|不能|不|勿|暂停|取消)\s*(?:再|急着|直接|把[^，,。；;\n]{0,12})?\s*关|先别|\b(?:don['’]?t|do not|not|never|no need to)\s+(?:\w+\s+)?clos\w+|\bkeep (?:it|them|both) open\b",
    )
    .ok()
});

/// Written later, by itself: they stay open after all.
static STAYS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:(?:那|还是|就|先|都|两个|全都?|嗯|不|no|ok|actually|oh)[\s,，]*)*(?:留着|开着|放着|别动|不要|不行|不对|(?:再|我再)(?:想想|看看)|(?:please\s+)?(?:leave|keep) (?:it|them|both|those)(?: \w+)?|暂停|撤回|收回.{0,6}|不着急|先(?:等|不|缓).{0,3}|等我看.{0,4}|等会儿?.{0,4}|(?:undo|scratch|forget)(?: that| it)?|let me (?:look|check|see).{0,8}|never ?mind)\s*(?:吧|了|呢|please)?$",
    )
    .ok()
});

/// Whether `text`, written after an order to close, may take it back: "等一下", "算了", "都留着吧".
fn takes_back(text: &str) -> bool {
    let ends = |c: char| "，,。.；;！!？?\n".contains(c);
    let stays = |s: &str| STAYS.as_ref().is_none_or(|r| r.is_match(s.trim()));
    holds(text) || forbids_push(text) || text.split(ends).any(stays)
}

/// Whether `text` leaves the PR at `url` out of what is to be closed: "18 关了，19 留着", "除了 19 都关了吧".
fn leaves_out(text: &str, url: &str) -> bool {
    let n = url.rsplit('/').next().unwrap_or_default();
    let re = Regex::new(&format!(
        r"(?i)(?:除了?|\bexcept(?: for)?|\bbut(?: not)?|\bkeep|\bleave)\s*#?{n}(?:\D|$)|(?:^|\D){n}\s*(?:就|都|先|还是|我)?\s*(?:留|开着|放着|有用|还要|再看|以外|之外)"
    ));
    re.is_ok_and(|r| r.is_match(text))
}

fn holds(text: &str) -> bool {
    NOT_CLOSED.as_ref().is_none_or(|r| r.is_match(text))
}

/// Whether `text` names the PR at `url`, in "19 20 关了吧" too.
fn is_told(text: &str, url: &str, known: &BTreeSet<String>) -> bool {
    static SIDE_BY_SIDE: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"(\d) +(#?\d)").ok());
    let listed = SIDE_BY_SIDE
        .as_ref()
        .map(|r| r.replace_all(text, "$1、$2").into_owned());
    speaks_of(listed.as_deref().unwrap_or(text), url, known)
}

/// Whether Quoll asked right before `said` to close the PR at `url`, and `said` names no PR of its own:
/// "要合并 #880、关掉 #873 吗？", "有道理，那就你那句" cost a card for #873 (real Claude, 12/31).
fn asked_before(
    items: &[CaptainMessage],
    said: &CaptainMessage,
    url: &str,
    known: &BTreeSet<String>,
) -> bool {
    let number = |u: &str| u.rsplit('/').next().map(str::to_owned);
    let asks = |line: &str| {
        let closes = line.contains('关') || line.to_lowercase().contains("clos");
        line.contains(['?', '？']) && closes && speaks_of(line, url, known)
    };
    let own = |c: char| c.is_ascii_digit() || matches!(c, '?' | '？');
    !said.body.contains(own)
        && !takes_back(&said.body)
        && shown_before(items, said, url).is_some_and(|m| {
            let shown = urls(&m.body);
            shown.contains(url)
                && shown.iter().filter(|u| number(u) == number(url)).count() == 1
                && m.body.lines().any(asks)
        })
}

/// Whether `said` has no number in it, and the person wrote of the PR at `url` before. "夜校 840 那个撤销迟到的
/// 按钮，再加一条", then "撤销迟到这个不做了，关掉" cost a card for #840 (real Claude, 12/31). The model reads which
/// of the PRs their words are about.
fn told_of_before(
    before: &[&CaptainMessage],
    said: &str,
    url: &str,
    known: &BTreeSet<String>,
) -> bool {
    !said.contains(|c: char| c.is_ascii_digit() || matches!(c, '?' | '？'))
        && before.iter().any(|m| is_told(&m.body, url, known))
}

/// The person's newest message with `words`, when it names the PR at `url`, answers a question about it or
/// goes on about it, and nothing they wrote in it or since may be against closing it.
fn ordering<'a>(
    items: &'a [CaptainMessage],
    words: &str,
    url: &str,
    known: &BTreeSet<String>,
) -> Option<&'a CaptainMessage> {
    let words = squeezed(words);
    let mine: Vec<_> = items.iter().filter(|m| spoken(m, items)).collect();
    let has = |m: &&CaptainMessage| {
        !m.body.starts_with("Answer to your question ") && squeezed(&m.body).contains(&words)
    };
    let at = mine.iter().rposition(has).filter(|_| !words.is_empty())?;
    let later = &mine[at + 1..];
    let named = is_told(&mine[at].body, url, known)
        || asked_before(items, mine[at], url, known)
        || told_of_before(&mine[..at], &mine[at].body, url, known);
    let clear = named
        && !mine[at..].iter().any(|m| holds(&m.body))
        && !leaves_out(&mine[at].body, url)
        && !later
            .iter()
            .any(|m| is_told(&m.body, url, known) || takes_back(&m.body));
    clear.then(|| mine[at])
}

/// A choice of a card that says it in Quoll's own words: "用 #763 的，#520 不要了" cost a second card for #520
/// (real Claude, 12/31).
fn clicked<'a>(
    items: &[CaptainMessage],
    cards: &'a [Ask],
    words: &str,
    url: &str,
    known: &BTreeSet<String>,
) -> Option<Told<'a>> {
    let words = squeezed(words);
    let (card, answer, at) = cards
        .iter()
        .filter(|a| a.closed_by.as_deref() == Some("user"))
        .filter_map(|a| Some((a, a.answer.as_deref()?, a.answered_at.as_deref()?)))
        .filter(|(a, ..)| urls(&a.body).contains(url))
        .max_by_key(|(_, _, at)| *at)?;
    let on_it = urls(&card.body);
    let same = |u: &&String| u.rsplit('/').next() == url.rsplit('/').next();
    let row = row_of(&card.id);
    let mut later = items
        .iter()
        .filter(|m| spoken(m, items) && m.created_at.as_str() > at && !m.body.starts_with(&row));
    let clear = !words.is_empty()
        && squeezed(answer).contains(&words)
        && is_told(answer, url, known)
        && on_it.iter().filter(same).count() == 1
        && !holds(answer)
        && !leaves_out(answer, url)
        && !later.any(|m| is_told(&m.body, url, known) || takes_back(&m.body));
    clear.then_some(Told {
        id: &card.id,
        text: answer,
        at,
    })
}

/// Words that may order it, typed or clicked.
struct Told<'a> {
    id: &'a str,
    text: &'a str,
    at: &'a str,
}

impl Captain {
    /// The order to close the PR of `p` in words that no pattern knows.
    pub(super) async fn told_to_close(&self, p: &PrOrder) -> Result<Option<Given>, CaptainError> {
        let (items, cards) = self.store.query(since)?;
        let shown = items.iter().any(|m| urls(&m.body).contains(&p.url));
        if !shown && !self.store.query(|c| sees_only(c, &p.url))? && !self.works_in(&p.url)? {
            return Ok(None);
        }
        let own: BTreeSet<String> = self.own_prs()?.into_iter().collect();
        let (open, prs) = self.open_now(&p.url, &own).await?;
        let known: BTreeSet<String> = open.keys().cloned().collect();
        let others: Vec<&str> = prs.iter().map(|o| o.url.as_str()).collect();
        let typed = ordering(&items, &p.words, &p.url, &known)
            .filter(|m| !has_twin(&m.body, &p.url, &others))
            .map(|m| Told {
                id: &m.id,
                text: &m.body,
                at: &m.created_at,
            });
        let clicked = || clicked(&items, &cards, &p.words, &p.url, &known);
        let Some(m) = typed.or_else(clicked) else {
            return Ok(None);
        };
        let at = ms_from_iso(m.at).unwrap_or_default();
        if self.rt.clock.now_ms() - at > FRESH_MS || is_used(&items, p, m.id) {
            return Ok(None);
        }
        let of = |url: &str| prs.iter().find(|o| o.url == url).map(Open::told);
        let going = Going {
            rules: &CLOSE,
            what: format!("close {}", of(&p.url).unwrap_or_else(|| p.url.clone())),
            others: (prs.iter().filter(|o| o.url != p.url))
                .map(Open::told)
                .collect(),
        };
        let quote = self.close_read.order(&self.rt, &self.store, &going).await;
        // Anew: they may have written while the model read.
        let (now, answered) = self.store.query(since)?;
        let still = ordering(&now, &p.words, &p.url, &known).is_some_and(|o| o.id == m.id)
            || self::clicked(&now, &answered, &p.words, &p.url, &known)
                .is_some_and(|o| o.id == m.id);
        let theirs = still
            && quote.is_some_and(|q| !bare(&q).is_empty() && bare(m.text).contains(&bare(&q)));
        Ok(theirs.then(|| Given::plain(m.id.to_owned(), at)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(i: usize, body: &str) -> CaptainMessage {
        CaptainMessage {
            id: format!("m_{i}"),
            run_id: "r_1".into(),
            turn_id: format!("t_{i}"),
            kind: captain_core::CaptainMessageKind::UserText,
            body: body.to_owned(),
            origin: captain_core::Origin::User,
            ok: None,
            created_at: format!("2026-12-28T04:0{i}:00.000Z"),
        }
    }

    #[test]
    fn the_order_names_the_pr_and_stands() {
        let url = "https://github.com/acme/app/pull/19";
        let known = BTreeSet::from([url.to_owned()]);
        let found = |all: &[&str]| {
            let rows: Vec<_> = all.iter().enumerate().map(|(i, b)| row(i, b)).collect();
            ordering(&rows, all[0], url, &known).is_some()
        };
        assert!(found(&["18 合掉，19 20 是我自己弄着玩的 关了吧"]));
        assert!(found(&["#19 is stale, close it", "人员页快一点"]));
        for later in [
            "辛苦了",
            "顺便把首页改一下",
            "再看看首页的颜色",
            "那 #20 呢",
            "不要忘了首页",
            "等下帮我看看首页",
            "留言板的字太小",
        ] {
            assert!(found(&["19 关了吧", later]), "{later}");
        }
        // Left to the model alone until 12/29 (exploratory TQ168).
        for later in [
            "算了",
            "等一下",
            "嗯，等一下",
            "还是算了",
            "等等",
            "先不要",
            "hold on",
            "no, wait",
            "我再想想",
            "先放着吧",
            "都留着",
            "两个都留着吧",
            "别动",
            "stop",
            "never mind",
            "actually leave them",
            "undo that",
            "暂停",
            "等我看一眼",
            "先缓缓",
            "撤回",
            "scratch that",
            "let me look first",
        ] {
            assert!(!found(&["19 关了吧", later]), "{later}");
        }
        for one in [
            "18 关了，19 留着",
            "18 关了吧 19 我再看看",
            "除了 19 都关了吧",
            "close 18, keep 19 open",
            "close everything but #19",
            "18 关了吧，19 有用",
        ] {
            assert!(!found(&[one]), "{one}");
        }
        for one in [
            "19 没人用，别留着了，关了吧",
            "19 关了吧，18 留着",
            "19 不要了，关掉",
            "close 19, keep 18 open",
        ] {
            assert!(found(&[one]), "{one}");
        }
        for all in [
            &["那两个关了吧"][..],
            &["#18 关了吧"],
            &["19 关了吧，20 先别关"],
            &["19 关了吧", "19 还是留着"],
            &["19 关了吧", "先别关"],
            &["19 关了吧", "19 20 都留着"],
            &["19 关了吧", "keep both open"],
        ] {
            assert!(!found(all), "{all:?}");
        }
    }

    #[test]
    fn a_yes_to_the_question_whether_to_close_it_is_read() {
        let of = |repo: &str, n: u32| format!("https://github.com/acme/{repo}/pull/{n}");
        let (keep, drop) = (of("school", 880), of("school", 873));
        let known = BTreeSet::from([keep.clone(), drop.clone(), of("shop", 873)]);
        let asked = format!(
            "[#873]({drop}) 和 [#880]({keep}) 改的是同一句。\n\n要合并 #880、关掉 #873 吗？"
        );
        let found = |asked: &str, said: &str, later: &str| {
            let mut quoll = row(1, asked);
            quoll.kind = captain_core::CaptainMessageKind::AssistantText;
            quoll.origin = captain_core::Origin::CaptainSay;
            ordering(&[quoll, row(2, said), row(3, later)], said, &drop, &known).is_some()
        };
        let yes = "有道理，那就你那句";
        assert!(found(&asked, yes, "首页改一下"));
        assert!(!found(&asked, yes, "等一下") && !found(&asked, yes, "873 还有用"));
        for no in ["880 合了吧", "算了", "先别关", "关了会怎样？"] {
            assert!(!found(&asked, no, "首页改一下"), "{no}");
        }
        let merge = asked.replace("、关掉 #873", "");
        assert!(!found(&merge, yes, "首页改一下"), "not asked");
        let twin = format!("{asked} {}", of("shop", 873));
        assert!(!found(&twin, yes, "首页改一下"), "of two repositories");
    }

    #[test]
    fn a_pr_they_wrote_of_before_is_named_by_what_it_is_about() {
        let url = "https://github.com/acme/school/pull/840";
        let known = BTreeSet::from([url.to_owned()]);
        let found = |all: &[&str], words: &str| {
            let rows: Vec<_> = all.iter().enumerate().map(|(i, b)| row(i, b)).collect();
            ordering(&rows, words, url, &known).is_some()
        };
        let (wish, drop) = (
            "夜校 840 那个撤销迟到的按钮，再加一条",
            "撤销迟到这个不做了，关掉",
        );
        assert!(found(&[wish, drop], drop));
        assert!(found(&[wish, drop, "人员页快一点"], drop));
        assert!(!found(&[drop], drop), "never spoken of");
        assert!(!found(&[wish, drop, "先别关"], drop));
        assert!(!found(&[wish, "撤销迟到的 39 不做了，关掉"], "关掉"));
        assert!(!found(&[wish, "要不要关掉？"], "要不要关掉"));
    }

    #[test]
    fn a_choice_that_drops_one_of_two_is_read() {
        let of = |repo: &str, n: u32| format!("https://github.com/acme/{repo}/pull/{n}");
        let (keep, drop) = (of("shop", 763), of("shop", 520));
        let known = BTreeSet::from([keep.clone(), drop.clone()]);
        let body = format!("两个 PR 改了同一句，用哪句？\n{keep}\n{drop}");
        let card = |id: &str, body: &str, answer: &str, at: &str| -> Ask {
            serde_json::from_value(serde_json::json!({
                "id": id, "author": "captain", "kind": "question", "body": body, "routeTo": "user",
                "state": "answered", "answer": answer, "closedBy": "user",
                "createdAt": "2026-12-28T04:00:00.000Z", "answeredAt": at,
            }))
            .unwrap()
        };
        let said = "用 #763 的，#520 不要了";
        let at = "2026-12-28T04:01:00.000Z";
        let one = card("a_1", &body, said, at);
        let found = |rows: &[CaptainMessage], cards: &[Ask], url: &str| {
            clicked(rows, cards, said, url, &known).is_some()
        };
        assert!(found(&[], std::slice::from_ref(&one), &drop));
        let later = |b: &str| found(&[row(2, b)], std::slice::from_ref(&one), &drop);
        assert!(later("首页改一下") && !later("等一下") && !later("520 还有用"));
        let both = card("a_2", &format!("{body}\n{}", of("school", 520)), said, at);
        assert!(!found(&[], &[both], &drop), "of two repositories");
        let newer = card("a_3", &drop, "先留着", "2026-12-28T04:02:00.000Z");
        assert!(!found(&[], &[one, newer], &drop));
    }
}

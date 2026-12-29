//! "19 20 是我自己弄着玩的 关了吧" is an order to close two PRs, and says more than a pattern knows: a card asked each
//! time (real Claude, 12/28 and 12/29, 4 of 4). A small model reads such words, as it does for a merge
//! (`pr_second_look.rs`). A PR that was closed can be opened again. The daemon itself looks that the words
//! are the person's, are of today, name the PR, and that nothing they wrote since speaks of it.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use captain_core::CaptainMessage;
use captain_protocol::CaptainError;
use regex::Regex;

use super::Captain;
use super::pr::{FRESH_MS, Given, PrOrder, is_used, spoken, squeezed};
use super::pr_green::since;
use super::pr_second_look::{Open, has_twin};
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

fn bare(text: &str) -> String {
    text.split_whitespace().collect()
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

/// The person's newest message with `words`, when it names the PR at `url` and nothing they wrote in it or
/// since may be against closing it.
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
    let clear = is_told(&mine[at].body, url, known)
        && !mine[at..].iter().any(|m| holds(&m.body))
        && !leaves_out(&mine[at].body, url)
        && !later
            .iter()
            .any(|m| is_told(&m.body, url, known) || takes_back(&m.body));
    clear.then(|| mine[at])
}

impl Captain {
    /// The order to close the PR of `p` in words that no pattern knows.
    pub(super) async fn told_to_close(&self, p: &PrOrder) -> Result<Option<Given>, CaptainError> {
        let (items, _) = self.store.query(since)?;
        let shown = items.iter().any(|m| urls(&m.body).contains(&p.url));
        if !shown && !self.store.query(|c| sees_only(c, &p.url))? && !self.works_in(&p.url)? {
            return Ok(None);
        }
        let own: BTreeSet<String> = self.own_prs()?.into_iter().collect();
        let (open, prs) = self.open_now(&p.url, &own).await?;
        let known: BTreeSet<String> = open.keys().cloned().collect();
        let Some(m) = ordering(&items, &p.words, &p.url, &known) else {
            return Ok(None);
        };
        let at = ms_from_iso(&m.created_at).unwrap_or_default();
        let others: Vec<&str> = prs.iter().map(|o| o.url.as_str()).collect();
        if self.rt.clock.now_ms() - at > FRESH_MS
            || is_used(&items, p, &m.id)
            || has_twin(&m.body, &p.url, &others)
        {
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
        let (items, _) = self.store.query(since)?;
        let still = ordering(&items, &p.words, &p.url, &known).is_some_and(|o| o.id == m.id);
        let theirs = still
            && quote.is_some_and(|q| !bare(&q).is_empty() && bare(&m.body).contains(&bare(&q)));
        Ok(theirs.then(|| Given {
            source: m.id.clone(),
            at,
            solves: false,
            unsaid: false,
            condition: None,
            wish: None,
            as_told: None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_order_names_the_pr_and_stands() {
        let url = "https://github.com/acme/app/pull/19";
        let known = BTreeSet::from([url.to_owned()]);
        let row = |i: usize, body: &str| CaptainMessage {
            id: format!("m_{i}"),
            run_id: "r_1".into(),
            turn_id: format!("t_{i}"),
            kind: captain_core::CaptainMessageKind::UserText,
            body: body.to_owned(),
            origin: captain_core::Origin::User,
            ok: None,
            created_at: format!("2026-12-28T04:0{i}:00.000Z"),
        };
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
}

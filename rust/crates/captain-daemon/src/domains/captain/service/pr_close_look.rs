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
use crate::domains::captain::pr_words::{speaks_of, urls};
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
        && !later.iter().any(|m| is_told(&m.body, url, known));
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
        let theirs =
            quote.is_some_and(|q| !bare(&q).is_empty() && bare(&m.body).contains(&bare(&q)));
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

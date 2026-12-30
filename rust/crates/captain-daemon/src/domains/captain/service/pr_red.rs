//! An order for a PR whose checks had failed before it: "夜校的 214 合了吧" was carried out at once, and only then the
//! person read that main was likely broken (real Claude, 12/30). They are asked once, in the chat.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use captain_core::{Ask, CaptainMessage};
use captain_protocol::CaptainError;
use regex::Regex;
use serde::Deserialize;

use super::pr::{Seen, conflict, spoken};
use super::pr_after::is_there;
use super::pr_agreed::is_read;
use super::pr_github::{Check, gh};
use crate::domains::captain::pr_words::{names, urls};
use crate::domains::git::ship::pr_buttons::repo_of;
use crate::domains::sources::failing::plain;

/// How many checks are named.
const NAMED: usize = 5;

static RED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:没有?|未|不)(?:能)?(?:通过|过)|失败|挂了|红|\b(?:fail(?:s|ed|ing|ure)?|red|broken|(?:not|n['’]t) pass(?:ed|ing)?)\b",
    )
    .ok()
});
/// Of checks that run once more: what they agree to is a merge after those.
static AGAIN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)重跑|重新跑|再跑|[就后再]合|\b(?:re-?run(?:s|ning)?|once|after|when)\b").ok()
});

/// Leave the PR as it is. Not with a word of the checks: "不用改，过了就合" waits for them.
static AS_IT_IS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^[^过绿]*(?:(?:不用|不必|不要|别|不)(?:再)?(?:改|修|动)|原样|\b(?:no changes?|don['’]?t change|as (?:it is|they are|is))\b)[^过绿]*$",
    )
    .ok()
});

/// Whether the message `source` says to leave the PR at `url` as it is, right after Quoll told that checks failed and
/// proposed to change it: "要我这样改 #1、#2 的说明，通过后合并吗？", "不用改，就这样合吧" was refused three times (real Claude,
/// 12/30). What waited in that question is the change they do not want.
pub(super) fn wants_it_as_it_is(items: &[CaptainMessage], source: &str, url: &str) -> bool {
    let Some(at) = items.iter().position(|m| m.id == source) else {
        return false;
    };
    let has = |re: &LazyLock<Option<Regex>>, t: &str| re.as_ref().is_some_and(|re| re.is_match(t));
    let mut before = (items[..at].iter().rev()).take_while(|m| !spoken(m, items));
    has(&AS_IT_IS, &items[at].body)
        && before.any(|m| {
            is_read(m, items) && has(&RED, &m.body) && names(&m.body, url, &BTreeSet::new())
        })
}

/// Whether `text`, a word of Quoll's, says that the checks of the PR at `url` failed.
fn tells_it_failed(text: &str, url: &str) -> bool {
    let has = |re: &LazyLock<Option<Regex>>, l: &str| re.as_ref().is_some_and(|re| re.is_match(l));
    let none = BTreeSet::new();
    let named = names(text, url, &none);
    // "它的检查没通过，还要合吗？" below the line with its number.
    let of_it = |l: &str| names(l, url, &none) || urls(l).is_empty() && !l.contains('#');
    named && (text.lines()).any(|l| has(&RED, l) && !has(&AGAIN, l) && of_it(l))
}

/// Whether the person knew that when they gave the order at `source`, a message or one of `cards`: Quoll had said it
/// right before, or asked them before.
pub(super) fn knew_it_failed(
    items: &[CaptainMessage],
    cards: &[Ask],
    source: &str,
    url: &str,
) -> bool {
    if let Some(card) = cards.iter().find(|a| a.id == source) {
        return tells_it_failed(&card.body, url);
    }
    let Some(at) = items.iter().position(|m| m.id == source) else {
        return false;
    };
    let mut right_before = true;
    let told = items[..at].iter().rev().any(|m| {
        right_before &= !spoken(m, items);
        let asked = right_before || m.body.contains(['?', '？']);
        asked && is_read(m, items) && tells_it_failed(&m.body, url)
    });
    let on_card = |a: &Ask| is_there(a, &items[at].created_at) && tells_it_failed(&a.body, url);
    told || cards.iter().any(on_card)
}

/// The names of those of `checks` that failed, each once.
fn names_of(checks: &[Check]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for c in checks.iter().filter(|c| c.has_failed()) {
        let name = plain(c.called());
        if !name.is_empty() && !all.contains(&name) {
            all.push(name);
        }
    }
    all
}

/// The checks that fail on the branch `base` of the repository of `url` as well; none when GitHub does not say.
async fn failing_on(url: &str, base: &str) -> Vec<String> {
    #[derive(Deserialize)]
    struct Runs {
        #[serde(default)]
        check_runs: Vec<Check>,
    }
    let Some(repo) = repo_of(url) else {
        return Vec::new();
    };
    let path = format!("repos/{repo}/commits/{base}/check-runs?per_page=100");
    let Ok(out) = gh(&["api", &path]).await else {
        return Vec::new();
    };
    let runs = serde_json::from_str::<Runs>(&out.stdout);
    runs.map_or_else(|_| Vec::new(), |r| names_of(&r.check_runs))
}

fn listed(names: &[String]) -> String {
    let some: Vec<String> = names.iter().take(NAMED).map(|n| format!("`{n}`")).collect();
    let more = match names.len().saturating_sub(NAMED) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!("{}{more}", some.join(", "))
}

/// The refusal to merge the PR at `url`, whose checks failed and whose person does not know it yet.
pub(super) async fn ask_first(url: &str, seen: &Seen) -> CaptainError {
    let failed = names_of(seen.all_checks());
    let base = &seen.base_ref_name;
    let there = if failed.is_empty() {
        Vec::new()
    } else {
        failing_on(url, base).await
    };
    let (old, new): (Vec<String>, Vec<String>) =
        failed.iter().cloned().partition(|n| there.contains(n));
    let which = if failed.is_empty() {
        String::new()
    } else {
        format!(": {}", listed(&failed))
    };
    let not_its_own = match (old.is_empty(), new.is_empty()) {
        (true, _) => String::new(),
        (false, true) => {
            format!(
                ". The same fails on {base} already, so it may not be this PR's doing: say so (only the names of the checks were compared, so do not say that this PR breaks nothing)"
            )
        }
        (false, false) => format!(
            ". Of these {} fails on {base} already, which may not be this PR's doing: say so",
            listed(&old)
        ),
    };
    conflict(format!(
        "Not done: the checks of this PR had failed before the order{which}, and the person may not know{not_its_own}."
    ))
    .with_hint(
        "First run this for the other PRs of the same order: those do not wait for the answer. Then ask once, in your reply in the chat and on no card, one question for all PRs that this said it of, with the number of each and which check failed (\"The checks of #7 failed (lint). Merge it all the same?\", in their language). When they say yes, run this again with those words as --words".to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/acme/app/pull/7";

    #[test]
    fn a_change_they_do_not_want_holds_nothing_up() {
        let says = |id: &str, kind: &str, body: &str| -> CaptainMessage {
            serde_json::from_value(serde_json::json!({
                "id": id, "runId": "r_1", "turnId": id, "origin": "user", "kind": kind, "body": body,
                "createdAt": "2026-12-26T01:00:00Z",
            }))
            .unwrap()
        };
        let as_is = |told: &str, words: &str| {
            let items = [
                says("m_1", "assistant_text", told),
                says("m_2", "user_text", words),
            ];
            wants_it_as_it_is(&items, "m_2", URL)
        };
        let told =
            "#6 已合并。还有两个没合：检查没过。\n\n要我这样改 #7、#8 的说明，通过后合并吗？";
        for words in ["不用改，就这样合吧", "原样合", "merge them as they are"] {
            assert!(as_is(told, words), "{words}");
        }
        for words in ["合吧", "不用改，过了就合", "改了再合"] {
            assert!(!as_is(told, words), "{words}");
        }
        assert!(!as_is("要改短 #7 的说明吗？", "不用改，合吧"));
        assert!(!as_is("#8 的检查没过，要改吗？", "不用改，合吧"));
    }

    #[test]
    fn what_tells_them_that_it_failed() {
        let link = format!("[#7]({URL})");
        for t in [
            format!("夜校的 {link} 的检查没通过（lint）。还要合吗？"),
            "#7 的检查失败了，照样合并吗？".into(),
            format!("还开着：\n- {link}：检查没过\n- #8：检查通过了"),
            format!("{link} 还没合。\n它的检查没有通过，还要合吗？"),
            "The checks of #7 failed (lint). Merge it all the same?".into(),
        ] {
            assert!(tells_it_failed(&t, URL), "{t}");
        }
        for t in [
            format!("还开着：\n- {link}：检查通过了\n- #8：检查没过"),
            "#7 上次检查没过，正在重跑。这次过了，我直接合并？".into(),
            "#7 检查通过了，合并吗？".into(),
            "#8 的检查没通过，还要合吗？".into(),
        ] {
            assert!(!tells_it_failed(&t, URL), "{t}");
        }
    }
}

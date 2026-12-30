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

/// Words that only checks have: "没过", "红了". Not "不过" ("but"), nor "没有过期".
static NOT_PASSED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(?:没有?|未)(?:能|全|都)*(?:通过|过(?:$|[^期滤时来去程度敏])|绿)|不(?:能)?通过(?:$|[^\p{Han}])|挂掉?了|红了(?:$|[^\p{Han}])|[0-9a-z`]\s*(?:失败了?\s*(?:$|[（(])|不过$)|",
        r"\b(?:(?:not|n['’]t) pass(?:ed|ing)?|(?:is|are|still) (?:red|failing)|failed\s*(?:$|\())",
    ))
    .ok()
});
/// Words that many a title has as well, "登录失败时的提示", so a check must stand beside them.
static WENT_WRONG: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)失败|红|[报出]错|\b(?:fail(?:s|ed|ing|ures?)?|red|broken?)\b").ok()
});
static A_CHECK: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)检查|测试|构建|编译|[一二两三四五几\d]\s*[个项]|\b(?:ci|(?:type)?checks?|tests?|lint|build|e2e|jobs?)\b",
    )
    .ok()
});
/// The words of a link are the PR's title.
static TITLE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\[[^\]\n]*\]\(").ok());
static STILL_RUNS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:正在|还在|在)跑|没跑完|跑完|\b(?:running|not (?:done|finished))\b").ok()
});

/// It failed once: "三个失败的测试修好了", "之前检查没过，现在过了".
static MENDED: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)修(?:好|复|了|掉)|\bfix(?:es|ed)?\b").ok());
static FINE_NOW: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:现在|这次|已经|都|全)+\s*(?:都|全)?(?:通过|过|绿)了?$|\b(?:now|all)\b.*\b(?:pass(?:es|ed|ing)?|green)\b",
    )
    .ok()
});
static OF_OTHERS: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)别的|其[他它余]|另|\d|\b(?:others?|rest)\b").ok());

fn has(re: &LazyLock<Option<Regex>>, text: &str) -> bool {
    re.as_ref().is_some_and(|re| re.is_match(text))
}

/// Whether a line of Quoll's says of checks that they failed. "#7 做好了，不过改动比较大" did, and "按钮改成红色" and
/// "登录失败时的提示": a red PR was merged unasked after them (exploratory TQ174, 12/30).
fn tells_failed(line: &str) -> bool {
    let bare = (TITLE.as_ref()).map_or_else(|| line.into(), |t| t.replace_all(line, "("));
    let runs = has(&STILL_RUNS, &bare);
    let ends = ['，', ',', '。', '；', ';', '：', ':', '！', '!', '？', '?'];
    let parts: Vec<&str> = bare.split(ends).map(str::trim).collect();
    let failed = parts.iter().position(|part| {
        let not_yet = runs && (part.contains("还没") || part.contains("not"));
        !has(&MENDED, part)
            && (!not_yet && has(&NOT_PASSED, part) || has(&WENT_WRONG, part) && has(&A_CHECK, part))
    });
    failed.is_some_and(|at| {
        let fine = |p: &&str| has(&FINE_NOW, p) && !has(&OF_OTHERS, p);
        !parts.iter().skip(at + 1).any(fine)
    })
}

/// Of checks that run once more: what they agree to is a merge after those.
static AGAIN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)重跑|重新跑|再跑|[就后再]合|\b(?:re-?run(?:s|ning)?|once|after|when)\b").ok()
});
/// They wait for something, or keep it back: "不用改，重跑一次再合".
static NOT_YET: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)等|重跑|重新|再(?:跑|合|说|看)|好了|先别|别合|不合|放着|我来|\b(?:wait|once|after|when|until|later|re-?run)\b",
    )
    .ok()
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
    let mut before = (items[..at].iter().rev()).take_while(|m| !spoken(m, items));
    let words = &items[at].body;
    has(&AS_IT_IS, words)
        && !has(&NOT_YET, words)
        && before.any(|m| {
            is_read(m, items)
                && m.body.lines().any(tells_failed)
                && names(&m.body, url, &BTreeSet::new())
        })
}

/// Whether `text`, a word of Quoll's, says that the checks of the PR at `url` failed.
pub(super) fn tells_it_failed(text: &str, url: &str) -> bool {
    let none = BTreeSet::new();
    let named = names(text, url, &none);
    // "它的检查没通过，还要合吗？" below the line with its number.
    let of_it = |l: &str| names(l, url, &none) || urls(l).is_empty() && !l.contains('#');
    named && (text.lines()).any(|l| tells_failed(l) && !has(&AGAIN, l) && of_it(l))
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
        for words in [
            "合吧",
            "不用改，过了就合",
            "改了再合",
            "不用改，重跑一次再合",
            "不用改，等 CI 好了合",
            "不用改，先别合",
        ] {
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
            "#7 红了（lint），还合吗？".into(),
            "#7 的 sonar 没过，还合吗？".into(),
            "#7 的检查跑完了，有一项失败：build。仍然合并吗？".into(),
            "#7 的检查没有全过，差 lint。还合吗？".into(),
            "#7 的 lint 报错了，还要合并吗？".into(),
            "#7: CI is red. Merge anyway?".into(),
            "#7 `lint` 没有通过，main 上也一样没过。还合吗？".into(),
            "#7 的检查没过，别的都过了。还合吗？".into(),
            "Lint fails on #7. Merge all the same?".into(),
            "#7 的 lint 不过，还合吗？".into(),
            "#7 did not pass lint. Merge it all the same?".into(),
        ] {
            assert!(tells_it_failed(&t, URL), "{t}");
        }
        for t in [
            format!("还开着：\n- {link}：检查通过了\n- #8：检查没过"),
            "#7 上次检查没过，正在重跑。这次过了，我直接合并？".into(),
            "#7 检查通过了，合并吗？".into(),
            "#8 的检查没通过，还要合吗？".into(),
            "#7 做好了，检查都过了，不过改动比较大。要合并吗？".into(),
            "#7 首页的按钮改成红色了，合吗？".into(),
            "#7 登录失败时的提示做好了，要合并吗？".into(),
            format!("[#7 Retry a failed test]({URL}) is done. Merge?"),
            "#7 fixes the broken link in the footer. Merge it?".into(),
            "#7 登录测试页做好了，按钮是红的。合吗？".into(),
            "#7 加了三个测试，覆盖支付失败。合吗？".into(),
            "#7 三个失败的测试修好了，合并吗？".into(),
            "#7 之前检查没过，现在过了。合并吗？".into(),
            "#7 的检查上次失败，这次通过了，合吗？".into(),
            "#7 不通过密码也能登录了，合吗？".into(),
            "#7 加了红点，还没有过期处理，合吗？".into(),
            "#7 的测试还没通过，正在跑。跑完合吗？".into(),
        ] {
            assert!(!tells_it_failed(&t, URL), "{t}");
        }
    }
}

//! "哪个先合？", Quoll lists its PRs in an order, "按你说的来": that is an order for the list, and cost a card
//! 3 times of 3 (real Claude, 12/27).

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::everyday::everyday;
use super::in_order::WHICH_FIRST;
use super::{Action, Said, matches, own_lines, quoted, regex, urls};

/// The whole message.
static AS_YOU_SAY: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)^\s*(?:(?:好的?|行|嗯|ok(?:ay)?)[，,\s]*)?(?:(?:那?就)?[按照]照?(?:你(?:说|列|排)的|这个|你的)(?:顺序)?(?:来|办|合)?|听你的|(?:let['’]?s )?go with (?:that|your) order|do it in (?:that|your) order)[吧。.！!\s]*$",
    )
});
/// Quoll's answer waits for something, or leaves one out: the order is then not for now, or not for all.
static BUT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)等|别|除|留|如果|要是|之后|以后|完再|才|暂|建议|还没|没过|没跑|失败|红|草稿|[^没无]有冲突|查不到|不能|不要|不该|",
        r"\b(?:wait\w*|if|until|after|once|but|except|fail\w*|red|draft|not|don['’]?t|should|suggest)\b",
    ))
});
static ONE_BY_ONE: LazyLock<Option<Regex>> = LazyLock::new(|| regex("分别合"));

/// The person's words as the check reads them.
pub(super) fn meant<'a>(said: &Said<'a>, action: Action, url: &str) -> Cow<'a, str> {
    if action != Action::Merge {
        return Cow::Borrowed(said.words);
    }
    if is_as_told(said) {
        return Cow::Borrowed("都合了吧"); // lang: as-is
    }
    // "四个都合了" could also tell of it, but not while GitHub says that they are open.
    let ours = said.own.contains(url) && said.open.contains(url);
    let words = ours.then(|| everyday(said.words)).flatten();
    let words = words.map_or(Cow::Borrowed(said.words), Cow::Owned);
    match super::all(&ONE_BY_ONE) {
        Some(re) => Cow::Owned(re.replace_all(&words, "都合").into_owned()), // lang: as-is
        None => words,
    }
}

/// Whether `said` takes up the order that Quoll just told, of PRs that are all its own and open.
fn is_as_told(said: &Said<'_>) -> bool {
    if quoted(said.words).is_some() || !matches(&AS_YOU_SAY, said.words) {
        return false;
    }
    let at = said.before.iter().rposition(|t| said.mine.contains(t));
    let Some((asked, answers)) = at.and_then(|at| said.before.get(at..)?.split_first()) else {
        return false;
    };
    let prs: BTreeSet<String> = answers.iter().flat_map(|t| urls(t)).collect();
    matches(&WHICH_FIRST, &own_lines(asked))
        && prs.len() > 1
        && prs
            .iter()
            .all(|u| said.own.contains(u) && said.open.contains(u))
        && !answers.iter().any(|t| matches(&BUT, t))
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Said, refusal};

    fn site(n: u32) -> String {
        format!("https://github.com/acme/site/pull/{n}")
    }

    /// Which of #1 to #3 are merged; #3 is a colleague's.
    fn merged(asked: &str, answer: &str, words: &str) -> Vec<u32> {
        let answer = [1, 2, 3].iter().fold(answer.to_owned(), |t, n| {
            t.replace(&format!("#{n}"), &format!("[#{n}]({})", site(*n)))
        });
        let said = Said {
            words,
            before: vec![asked, &answer],
            mine: vec![asked],
            open: [1, 2, 3].map(site).into(),
            own: [1, 2].map(site).into(),
            ..Said::default()
        };
        let given = |n: &u32| refusal(&said, Action::Merge, &site(*n), None).is_none();
        [1, 2, 3].into_iter().filter(given).collect()
    }

    const ORDER: &str = "**哪个先合都行**：各改各的模块，互不依赖，现在检查都是绿的，也没有冲突。想要个顺序就按编号来：\n1. #1 short_name\n2. #2 uniq";

    #[test]
    fn an_order_that_was_told_is_taken_up() {
        for words in ["按你说的来", "就按你说的来吧", "好，按这个顺序合", "听你的"]
        {
            assert_eq!(merged("哪个先合？", ORDER, words), [1, 2], "{words}");
        }
        for words in [
            "按你说的来，#2 先等等",
            "按你说的改",
            "你说的对",
            "按你说的来？",
        ] {
            assert!(merged("哪个先合？", ORDER, words).is_empty(), "{words}");
        }
        // Another question, a condition, one that is not Quoll's own.
        assert!(merged("#1 改了什么？", ORDER, "按你说的来").is_empty());
        for answer in [
            "先 #1，等 Rosa 看过再合 #2",
            "先 #1。#2 的检查还没过",
            "先 #1，#2 有冲突",
            "#1、#2、#3",
            "先 #1",
        ] {
            let merged = merged("哪个先合？", answer, "按你说的来");
            assert!(merged.is_empty(), "{answer}");
        }
    }
}

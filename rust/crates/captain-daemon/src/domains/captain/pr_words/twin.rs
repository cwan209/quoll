//! "嗯，55 也合" answered a question about the #55 of one repository, and the other repository had a #55 of
//! Quoll's own too, which the person had told it to leave: the number alone let both be merged (found after
//! a day with real Claude, 12/29).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::{Said, all, regex, urls};

/// How many of the newest texts may not speak of the other PR, unless the newest one asks about this one.
const RECENT: usize = 4;

/// Whether `text` has the number of the PR at `url`, and not the repository.
fn says_number_only(text: &str, url: &str) -> bool {
    let Some((repo, number)) = url.split_once("/pull/") else {
        return false;
    };
    let name = repo.rsplit('/').next().unwrap_or_default();
    let mut numbers = text.split(|c: char| !c.is_ascii_digit());
    numbers.any(|n| n == number) && !text.contains(name)
}

/// What Quoll calls a repository: "夜校 [#88 退课按钮](https://github.com/acme/evening-school/pull/88)".
static CALLED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(\p{Han}{2,8})(?:的|\s)*(?:PR\s*)?(?:\[[^\]\n]{0,80}\]\(|[（(]?)(https://github\.com/[\w.-]+/[\w.-]+)/pull/",
    )
});
/// The word before a number: "夜校的 90", "珠子店 #90".
static PLACED: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(\p{Han}{2,8}?)(?:的|\s)*#?(\d{1,7})"));

/// Words that stand before a number and name no repository. After "可以合并 …/api/pull/12", "合并 41 吧" was an order
/// for the #41 of api, though Quoll had asked about the one of site (exploratory TQ172, 12/30).
static NO_NAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?:合并?|并|合进|解决|处理|关[闭掉]?|推送?|提交|审|看|改|修复?|发|打?开|进|放|送|上|下|做|查|等|留|动|碰|重跑|重开|更新|检查|测试|通过|冲突|",
        r"可以|能|要|想|还有|以及|包括|另外|其他|剩下|现在|已经|刚才?|今天|昨天|然后|所以|先|再|也|都|就|只|把|和|跟|与|或者?|是|有|在|到|给|对|比|叫|让|了|吧|吗|过|第|",
        r"[这那哪一两几个]|草稿|任务|分支|请求|编号|改动|代码|问题|标题|链接|地址|仓库|项目|新的?|旧的?|你|我|他|它|们)$",
    ))
});

/// The repository whose name in Chinese stands before the number of the PR at `url` in `text`, by what the texts
/// `before` call it; None when they call two so, or none. The news of bead-shop's #90 quoted "夜校的 90 要等多久"
/// (real Claude, 12/29).
fn placed_in<'a>(text: &str, before: impl Iterator<Item = &'a str>, url: &str) -> Option<&'a str> {
    let number = url.rsplit('/').next().unwrap_or_default();
    let hit = (all(&PLACED)?.captures_iter(text))
        .find(|c| c.get(2).is_some_and(|n| n.as_str() == number))?;
    let place = hit.get(1)?.as_str();
    if super::matches(&NO_NAME, place) {
        return None;
    }
    let called = all(&CALLED)?;
    let mut repos: BTreeSet<&str> = BTreeSet::new();
    for text in before {
        for c in called.captures_iter(text) {
            let (Some(name), Some(repo)) = (c.get(1), c.get(2)) else {
                continue;
            };
            // "还有夜校", "那夜校的 90".
            let is_it = |name: &str| name.ends_with(place) || place.ends_with(name);
            if is_it(name.as_str().trim_end_matches('的')) {
                repos.insert(repo.as_str());
            }
        }
    }
    repos.first().copied().filter(|_| repos.len() == 1)
}

/// Whether `text` says in Quoll's word for it, by the texts `before`, that its number is of the repository of `url`.
pub fn is_placed_here<'a>(text: &str, before: impl Iterator<Item = &'a str>, url: &str) -> bool {
    placed_in(text, before, url).is_some_and(|repo| url.starts_with(&format!("{repo}/pull/")))
}

/// Whether `other` is a PR with the number of the one at `url`, in another repository.
#[must_use]
pub fn is_twin(other: &str, url: &str) -> bool {
    let number = |u: &str| u.rsplit('/').next().map(str::to_owned);
    other != url && number(other) == number(url)
}

/// Whether the number in `text` is the one of a PR in another repository: the newest of the texts `before`
/// it, newest first, that names either one names that one alone. Those in `over` are merged or closed.
pub fn is_of_a_twin<'a>(
    text: &str,
    before: impl Iterator<Item = &'a str> + Clone,
    url: &str,
    over: &BTreeSet<String>,
) -> bool {
    if !says_number_only(text, url) {
        return false;
    }
    if let Some(repo) = placed_in(text, before.clone(), url) {
        return !url.starts_with(&format!("{repo}/pull/"));
    }
    let open_twin = |u: &String| is_twin(u, url) && !over.contains(u);
    let is_either = |prs: &BTreeSet<String>| prs.iter().any(|u| u == url || open_twin(u));
    (before.map(urls).find(is_either)).is_some_and(|prs| !prs.contains(url))
}

/// Whether the number in the person's words may be the one of a PR in another repository. It is this one's
/// when the chat spoke of this one last.
pub(super) fn is_unclear(said: &Said<'_>, url: &str) -> bool {
    if !says_number_only(said.words, url) {
        return false;
    }
    if let Some(repo) = placed_in(said.words, said.before.iter().copied(), url) {
        return !url.starts_with(&format!("{repo}/pull/"));
    }
    let is_twin = |u: &String| is_twin(u, url);
    let named: Vec<BTreeSet<String>> = said.before.iter().rev().map(|t| urls(t)).collect();
    let twin = |prs: &BTreeSet<String>| prs.iter().any(is_twin);
    if !twin(&said.own) && !named.iter().any(twin) {
        return false;
    }
    let Some(at) = named.iter().position(|prs| prs.contains(url) || twin(prs)) else {
        return true;
    };
    let asks = (said.before.iter().rev().nth(at)).is_some_and(|t| t.contains(['?', '？']));
    named.get(at).is_some_and(twin) || (!asks && named.iter().take(RECENT).any(twin))
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Said, refusal};
    use super::{is_of_a_twin, is_placed_here};

    const SITE: &str = "https://github.com/acme/site/pull/41";
    const API: &str = "https://github.com/acme/api/pull/41";

    /// Whether `words` merge Quoll's own #41 of each repository, after `before`.
    fn merged(words: &str, before: &[&str]) -> [bool; 2] {
        [SITE, API].map(|url| {
            let said = Said {
                words,
                before: before.to_vec(),
                open: [url.to_owned()].into(),
                own: [SITE.to_owned(), API.to_owned()].into(),
                ..Said::default()
            };
            refusal(&said, Action::Merge, url, None).is_none()
        })
    }

    #[test]
    fn it_is_the_one_that_was_spoken_of_last() {
        let asks = format!("{API} 检查过了也合并吗？");
        let news = format!("{SITE} 的冲突解决了");
        for words in ["嗯，41 也合", "#41 合了吧"] {
            assert_eq!(merged(words, &[&asks]), [false, true], "{words}");
            assert_eq!(merged(words, &[&news, &asks]), [false, true], "{words}");
        }
        let long_ago = [&*asks, "好", "a", "b", &*news];
        assert_eq!(merged("#41 合了吧", &long_ago), [true, false]);
    }

    #[test]
    fn it_is_neither_when_both_were_spoken_of() {
        let both = format!("{SITE} 和 {API} 都好了");
        let (one, other) = (format!("{SITE} 好了"), format!("{API} 好了"));
        for before in [&[&*both] as &[&str], &[&one, &other], &[&other, &one], &[]] {
            assert_eq!(merged("#41 合了吧", before), [false, false], "{before:?}");
        }
    }

    #[test]
    fn the_repository_says_which() {
        let both = format!("{SITE} 和 {API} 都好了");
        assert_eq!(merged(&format!("{SITE} 合了吧"), &[&both]), [true, false]);
        assert_eq!(merged("acme/api#41 合了吧", &[&both]), [false, true]);
    }

    /// The news of evening-school's #55 quoted "嗯，55 也合", which was about bead-shop's.
    #[test]
    fn words_about_the_other_one_are_not_about_this_one() {
        let (asks, news) = (format!("{API} 也合并吗？"), format!("{SITE} 有冲突"));
        let of_api = |text: &str, before: &[&str], url: &str| {
            is_of_a_twin(text, before.iter().rev().copied(), url, &[].into())
        };
        assert!(of_api("嗯，41 也合", &[&news, &asks], SITE));
        assert!(!of_api("嗯，41 也合", &[&news, &asks], API));
        assert!(!of_api("41 你解决吧", &[&asks, &news], SITE));
        assert!(!of_api("site 41 你解决吧", &[&news, &asks], SITE));
        assert!(!of_api("41 你解决吧", &[], SITE));
        // The other one is merged.
        let of = |over: &str| {
            let before = [&*asks].into_iter();
            is_of_a_twin("41 检查没过吧", before, SITE, &[over.to_owned()].into())
        };
        assert!(of(SITE) && !of(API));
    }

    /// The news of bead-shop's #90 quoted "65 合。夜校的 90 要等多久，需要我做什么？" (real Claude, 12/29).
    #[test]
    fn what_quoll_calls_a_repository_says_which() {
        let list =
            format!("- 夜校 [#41 退课按钮]({SITE})：能合\n- 珠子店 [#41 数钱箱]({API})：能合");
        let news = format!("{API} 已改好");
        let of_other = |text: &str, before: &[&str], url: &str| {
            is_of_a_twin(text, before.iter().rev().copied(), url, &[].into())
        };
        for text in [
            "65 合。夜校的 41 要等多久",
            "那夜校的 #41 呢",
            "夜校 41 也合",
        ] {
            assert!(of_other(text, &[&list, &news], API), "{text}");
            assert!(!of_other(text, &[&list, &news], SITE), "{text}");
        }
        // Never called so, or both are.
        let both = format!("夜校 {SITE} 和夜校 {API}");
        for before in [&news, &both] {
            assert!(
                !of_other("夜校的 41 也合", &[before, &news], API),
                "{before}"
            );
        }
        assert!(is_placed_here(
            "夜校的 41 合了吧",
            [&*list].into_iter(),
            SITE
        ));
        assert!(!is_placed_here(
            "夜校的 41 合了吧",
            [&*list].into_iter(),
            API
        ));
        assert!(!merged("夜校的 #41 合了吧", &[&list, &news])[1]);
    }

    #[test]
    fn a_verb_is_no_name_of_a_repository() {
        let api = API.replace("41", "12");
        let asks = format!("{SITE} 也合并吗？");
        for (older, words) in [
            (format!("可以合并 {api} 了"), "合并 41 吧"),
            (format!("已经合并 [#12 数钱箱]({api})"), "合并 #41"),
            (format!("我先合并 {api}"), "嗯，先合并 41"),
        ] {
            assert_eq!(merged(words, &[&older, &asks]), [true, false], "{words}");
            let before = [&*asks, &*older].into_iter();
            assert!(!is_of_a_twin(words, before, SITE, &[].into()), "{words}");
        }
        let called = format!("- 珠子店 {API}\n- 夜校 {SITE}");
        for (words, url) in [("合并夜校的 41 吧", SITE), ("合并珠子店 41 吧", API)] {
            assert!(
                is_placed_here(words, [&*called].into_iter(), url),
                "{words}"
            );
        }
    }
}

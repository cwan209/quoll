//! "#41 还要改", said before "都合了吧": what the person wants changed in a PR before it is merged. The
//! words alone cannot say whether that was done since; `service/pr_mended.rs` looks at the PR.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::ranges::in_full;
use super::{URL, matches, own_lines, prs_by_number, regex, urls, without};

static WISH: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)改|修|有(?:点|个|些|一些)?小?问题|有\s*bug|坏了|不对|没做完|还没好|",
        r"\b(?:needs? (?:more |some |a )?(?:work|changes?|fix|fixing)|broken|please (?:fix|change)|has (?:a |some )?(?:bugs?|problems?|issues?))\b",
    ))
});

/// A question, what is done already, a condition, a conflict (`solve.rs`), and what is changed on
/// GitHub without a commit.
static NO_WISH: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)[?？]|吗|什么|哪|怎么|的话|如果|有问题(?:就|再|找|跟|告诉)|冲突|标题|描述|",
        r"(?:改|修)(?:好|完|过|了|得|动)|已经?(?:改|修)|刚(?:改|修)|是(?:来|用来)?(?:改|修)\S+的\s*$|",
        r"\b(?:if|conflicts?|title|description|fixed|changed)\b",
    ))
});

/// What takes such a wish back, or says that it was met.
static FINE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)(?:不用|不必|不需要|先别|别|不要|没必要)再?(?:改|修)|不(?:改|修)了|算了|没有?(?:什么)?问题|没毛病|可以了|",
        r"(?:改|修)(?:好|完)了|(?:改|修)得(?:很|挺)?(?:好|不错)|现在好了|",
        r"\b(?:no (?:changes?|problems?|issues?)|as (?:it )?is|(?:looks|is) (?:good|fine|ok|okay)(?: now)?|never mind)\b",
    ))
});

/// "#41 合吧" takes back what they found before.
static MERGE_IT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^(?:可以|能|那|就|现在|直接|你|先|都|把|一起)*(?:合并?|merge)(?:掉|了|进去|一下)*$|",
        r"^(?:ok(?:ay)?|yes|please|now|you|can|go ahead|and|it|merge)*merge(?:it|now|please)*$",
    ))
});

/// What a message says of a PR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word {
    /// It is well as it is.
    Fine,
    /// They want it changed.
    Change,
}

/// What they say about the PR at `url` in `message`, or None.
fn word(message: &str, url: &str) -> Option<Word> {
    let number = url.rsplit('/').next().unwrap_or_default();
    let own = in_full(&own_lines(message), &BTreeSet::from([url.to_owned()]));
    let mut found = None;
    for sentence in own.split(['.', '。', ';', '；', '!', '！', '\n']) {
        // "#41 可以，按钮还要改" goes on about #41.
        let mut about = false;
        for part in sentence.split([',', '，']) {
            let (prs, numbers) = (urls(part), prs_by_number(&without(&URL, part)));
            if !prs.is_empty() || !numbers.is_empty() {
                about = prs.contains(url) || numbers.contains(number);
            }
            if !about {
                continue;
            }
            if matches(&FINE, part) || matches(&MERGE_IT, &bare(part)) {
                found = Some(Word::Fine);
            } else if matches(&NO_WISH, part) {
            } else if matches(&WISH, part) {
                found = Some(Word::Change);
            }
        }
    }
    found
}

/// `part` without the names of PRs, spaces and small words.
fn bare(part: &str) -> String {
    static NAMES: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(
            r"(?i)https://\S+|(?:[\w.-]+/[\w.-]+)?#\d+|\bprs?\b\s*\d*|[和跟与、呢吧啊的那这个]|\band\b|[\p{P}\s]",
        )
    });
    without(&NAMES, part).split_whitespace().collect()
}

/// The newest of their messages `mine` that asks for a change in the PR at `url`, unless a later one says that the PR
/// is well as it is.
#[must_use]
pub fn wants_a_change(mine: &[&str], url: &str) -> Option<usize> {
    let mut found = mine.iter().enumerate().rev();
    let (at, word) = found.find_map(|(i, m)| Some((i, word(m, url)?)))?;
    (word == Word::Change).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL_41: &str = "https://github.com/acme/app/pull/41";

    #[test]
    fn a_change_they_want_first() {
        let found = |mine: &[&str]| wants_a_change(mine, URL_41);
        for m in [
            "#41 还要改",
            "#41 有问题，按钮点不动",
            "#41 可以，按钮还要改",
            "#42 看过了，#41 要改一下",
            "把 #41 的按钮改大一点",
            "#41 needs work",
            "PR 41 has a bug",
        ] {
            assert_eq!(found(&[m]), Some(0), "{m}");
            assert_eq!(found(&[m, "谢谢"]), Some(0), "{m}");
            assert_eq!(found(&[m, "#41 没问题"]), None, "{m}");
        }
        for m in [
            "#41 改了什么？",
            "#41 有问题吗",
            "#41 有问题就告诉我",
            "#41 没问题",
            "#41 改得不错",
            "#41 看过了，#42 还要改",
            "#42 还要改",
            "按钮还要改",
            "#41",
            "合并 #41",
        ] {
            assert_eq!(found(&[m]), None, "{m}");
        }
    }
}

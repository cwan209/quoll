//! "可以合了", "这些都合了吧", "合了吧，辛苦", "#1 到 #4 都合了": of 115 everyday ways to say merge, tried on
//! the check by itself, 68 were refused, and each refusal is a card (12/27). Read here as the form the
//! check knows. A pattern has to fit a whole part of the message: a word it does not know is left for the
//! check to judge.

use std::sync::LazyLock;

use regex::Regex;

use super::ranges::TWO_OR_MORE;
use super::{matches, regex, without};

/// A nod or thanks before the order.
static NOD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^\s*(?:(?:可以|行|好的?|嗯|挺好的?|很好|不错|完美|漂亮|就这样|辛苦|没问题|没毛病|对的?|是的|多?谢谢?|都?批准|",
        r"ok(?:ay)?|got it|great(?: work| job)?|nice(?: work)?|perfect|awesome|thanks|sure|yes)(?:了|啦|吧)?\s*(?:[，,。.!！]\s*)|👍\s*)+",
    ))
});
/// Thanks, or what comes after the merge and changes nothing about it.
static AFTER: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)\s*[，,。.!！]\s*(?:辛苦了?|多?谢谢?|thanks|thank you|",
        r"(?:然后|接着|再)?(?:继续)?(?:做|开始)?(?:下一个|下个)(?:任务)?|",
        r"合完(?:之?后|以后)?(?:告诉我|通知我|跟我说|和我说)(?:一声|一下)?|",
        r"(?:别|不用|不必)(?:再|来)*问我?了?|(?:就)?[按照]照?你(?:说|列|排)的(?:先后|顺序|次序)?来)[吧。.!！\s]*$",
    ))
});
/// All of them, counted or not.
static ALL_OF_THEM: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let of =
        format!(r"[这那]\s*(?:些|几\s*个)|[这那]?\s*(?P<n>{TWO_OR_MORE})\s*个|所有的?|全部的?");
    let how = r"都|全部?|一起|按顺序|依次|挨个|逐个";
    let merge = r"(?:合(?:了|掉|进去)|合并了?|合)";
    regex(&format!(
        r"(?i)^\s*(?:把\s*)?(?:(?P<of>{of})\s*(?:prs?)?\s*)?(?:就|也|可以|\s)*(?P<how>(?:(?:{how})\s*)*)(?:可以)?{merge}[吧啦了]*[。.!！\s]*$|^\s*合并?\s*(?P<every>所有|全部)的?\s*(?:prs?)?[吧。.!！\s]*$|^\s*merge all of (?P<these>these|those)(?: prs)?[.!\s]*$"
    ))
});
/// "一起合并" may make one of them.
static INTO_ONE: LazyLock<Option<Regex>> = LazyLock::new(|| regex("一起.*合并"));
static ONE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"^\s*(?:这个|那个)?\s*(?:就)?\s*(?:可以)?\s*(?:合(?:了|掉)?|合并了?)[吧啦了]*[。.!！\s]*$",
    )
});
/// "把 #1 和 #2 合了", "都合了": an order without its 吧. Had they merged it themselves, it would not be open.
static DONE: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?:把|都|全|也)[^，,。.!！?？\n]*合了\s*$"));
/// But not where somebody tells of a merge.
static TOLD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(r"已|早|昨|刚|我|你|他|她|它|谁|之前|以为|说|看|等|别|不|没|如果|要是|就都|就把|后")
});

/// `words` in the form the check knows, when there is one.
pub(super) fn everyday(words: &str) -> Option<String> {
    if words.contains('\n') || words.contains(['?', '？', '>', '"', '“']) {
        return None;
    }
    let plain = without(&AFTER, words);
    let plain = without(&NOD, &plain);
    let plain = plain.trim();
    if let Some(all) = ALL_OF_THEM.as_ref()?.captures(plain) {
        let count = all.name("n").map(|n| n.as_str());
        let how = all.name("how").is_some_and(|h| !h.is_empty());
        if matches(&INTO_ONE, plain) {
            return None;
        }
        if let Some(n) = count {
            return Some(format!("{n}个都合了吧")); // lang: as-is
        }
        if how
            || ["of", "every", "these"]
                .iter()
                .any(|g| all.name(g).is_some())
        {
            return Some("都合了吧".to_owned()); // lang: as-is
        }
    }
    if matches(&ONE, plain) {
        return Some("合了吧".to_owned()); // lang: as-is
    }
    let last = plain.rsplit(['，', ',', '。']).next().unwrap_or(plain);
    if matches(&DONE, last) && !matches(&TOLD, &last.replace("其他", "其余")) {
        // "先把 #1 和 #2 合了": the others wait, not these.
        let now = plain.strip_prefix('先').filter(|p| p.starts_with('把'));
        return Some(format!("{}吧", now.unwrap_or(plain)));
    }
    (plain != words.trim()).then(|| plain.to_owned())
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Said, refusal};

    fn site(n: u32) -> String {
        format!("https://github.com/acme/site/pull/{n}")
    }

    /// Which of the PRs Quoll just told of are merged; the last one open is a colleague's.
    fn merged(told: &[u32], words: &str) -> Vec<u32> {
        let links: Vec<String> = told
            .iter()
            .map(|n| format!("- [#{n}]({})", site(*n)))
            .collect();
        let done = format!("做完了，检查都过了：\n{}", links.join("\n"));
        let said = Said {
            words,
            before: vec![&done],
            open: [1, 2, 3, 4, 5].map(site).into(),
            own: [1, 2, 3, 4].map(site).into(),
            alone: true,
            ..Said::default()
        };
        let given = |n: &u32| refusal(&said, Action::Merge, &site(*n), None).is_none();
        [1, 2, 3, 4, 5].into_iter().filter(given).collect()
    }

    #[test]
    fn all_of_them() {
        for words in [
            "都合了",
            "都可以合了",
            "全合了",
            "全部合进去",
            "一起合了吧",
            "这四个都合了",
            "可以，都合",
            "Got it, merge them all",
            "Great work, merge all of these",
            "都合了吧，然后继续下一个",
            "都合了吧，合完告诉我一声",
            "合并所有 PR",
            "把这些都合了",
            "这几个 PR 可以合了",
            "行，都合了",
            "#1 到 #4 都合了",
            "1、2、3、4 都合了",
            "按顺序合了吧",
            "依次合并",
            "👍 都合了",
            "都批准了，都合吧",
            "行，四个都合了吧，按你说的先后来",
            "四个都合了吧，不用再问我",
            "对，都合了",
        ] {
            assert_eq!(merged(&[1, 2, 3, 4], words), [1, 2, 3, 4], "{words}");
        }
        assert_eq!(merged(&[1, 2, 3, 4], "先把 #1 和 #2 合了"), [1, 2]);
        assert_eq!(merged(&[1, 2], "两个一起合了"), [1, 2]);
        assert_eq!(merged(&[1, 2, 3, 4], "除了 #4 都合了"), [1, 2, 3]);
        assert_eq!(merged(&[1, 2, 3, 4], "#4 先不合，其他都合了"), [1, 2, 3]);
        for words in [
            "都合了？",
            "都合了吗",
            "昨天都合了",
            "我都合了",
            "已经都合了",
            "都合了再说",
            "先别都合了",
            "没过的话都别合",
            "一起合并成一个",
            "一起合并",
            "可以，等 Rosa 看完都合了",
            "都合了吧，等 Rosa 看过",
            "这三个都合了",
            "三个一起合了",
            "先把 #1 看完",
            "先别把 #1 和 #2 合了",
            "Rosa 说都合了",
            "合完告诉我一声",
            "辛苦了，先放着",
            "四个都合了吧，按 Rosa 说的来",
            "四个都合了吧，按你说的先等等",
            "都合了吧，先别问我",
            "Rosa 也合了",
        ] {
            assert!(merged(&[1, 2, 3, 4], words).is_empty(), "{words}");
        }
    }

    #[test]
    fn the_one() {
        for words in [
            "可以合了",
            "可以，合吧",
            "合了吧，辛苦",
            "合了吧，接着做下一个",
            "这个合了",
            "这个可以合",
            "就这样，合了吧",
            "完美，合了吧",
            "对，合了吧，别再问我",
        ] {
            assert_eq!(merged(&[1], words), [1], "{words}");
            assert!(merged(&[1, 2], words).is_empty(), "{words}: which of two");
        }
        for words in [
            "可以合了吗",
            "不可以合",
            "可以",
            "这个合了会坏吗",
            "合完告诉我一声",
            "这个可以先不合",
            "可以合了，等 CI 绿了",
        ] {
            assert!(merged(&[1], words).is_empty(), "{words}");
        }
    }
}

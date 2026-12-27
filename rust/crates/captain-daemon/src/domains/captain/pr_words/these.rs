//! "检查通过后，把 bits 的 #1 和 #2 一起合并吗？" with the button "检查都通过后，合并 #1 和 #2": the first click on a
//! card for two PRs did nothing, 6 times of 6 (real Claude, 12/27). The button names them, and the card has
//! the address of each; what is left to look at is that the question asks for that and for nothing else.

use std::sync::LazyLock;

use regex::Regex;

use super::beside::plain_question;
use super::several::{asked_sentence, prs_by_number};
use super::waits_for::who_agreed;
use super::{Action, NUMBER, URL, all, is_plain, matches, regex, replaced, urls};

/// A wait for the checks in a question, however the merge follows.
static ONCE_PASSED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)的?\s*(?:检查|测试|\bci\b)\s*(?:都|也|全部?|一)*\s*(?:通过|过|变?绿)了?\s*(?:之后|以后|后|的话|就|再)|",
        r"\b(?:once|when|after|as soon as)\s+(?:(?:the|all|its|their)\s+)*(?:checks|ci|tests)\s+(?:(?:have|has|are|is|all)\s+)*(?:pass(?:es|ed)?|green)\b",
    ))
});

/// Whether the question of a card waits for the checks.
pub(super) fn waits_for_checks(question: &str) -> bool {
    asked_sentence(question).is_some_and(|s| matches(&ONCE_PASSED, &plain_question(s)))
}

/// What a question may say around its PRs and still ask for no more than their merge now. Anything else
/// ("明天", "成一个", "Rosa 点头") may be what it waits for.
static AROUND: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)现在|直接|一起|一并|一次|合并|合进去|合|可以|能|要不要|是否|把|将|要|都|也|吗|呢|吧|了|的|这?[两俩二三四五六七八九十]\s*个|这?俩|[\s，,、。：:()（）*和与跟及&-]|",
        r"\b(?:merge|both|all|of|them|the|prs?|pull requests?|and|now|together|shall|should|i|do|you|want|me|to|please)\b",
    ))
});
/// Asks after somebody whose yes the button tells.
static ASKS_THEM: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)[在还]?等|[他她]们?|看过|点头|同意|批准|没意见|\b(?:waiting for|has|have|approved?|agreed?|seen)\b",
    )
});

/// `answer` without the yes of somebody that the card asks for: "Rosa 都看过了，合并 #1 和 #2".
pub(super) fn without_their_yes(question: &str, answer: &str) -> Option<(String, String)> {
    let (first, rest) = answer.split_once(['，', ','])?;
    let who = who_agreed(first)?;
    question
        .to_lowercase()
        .contains(&who)
        .then(|| (who, rest.trim().to_owned()))
}

/// Whether the card `question` asks for the merge of the PRs that the button `answer` names, each of which it
/// gives one address for, the one at `url` among them. `who`: whose yes the button told.
pub(super) fn asks_for_these(question: &str, answer: &str, who: Option<&str>, url: &str) -> bool {
    let clicked = prs_by_number(answer);
    let on_card = urls(question);
    let one_address = |n: &String| {
        let end = format!("/{n}");
        on_card.iter().filter(|u| u.ends_with(&end)).count() == 1
    };
    let this = url.rsplit('/').next().unwrap_or_default();
    let named = clicked.contains(this) && on_card.contains(url) && clicked.iter().all(one_address);
    let plain = Action::Merge.asked_for(answer) && is_plain(answer, Action::Merge);
    let Some(asked) = asked_sentence(question).filter(|_| named && plain) else {
        return false;
    };
    let asked = plain_question(asked);
    if prs_by_number(&replaced(&URL, &asked, "#$2")) != clicked || !Action::Merge.asked_for(&asked)
    {
        return false;
    }
    let repo = url.rsplit('/').nth(2).unwrap_or_default().to_lowercase();
    let left = replaced(&NUMBER, &replaced(&URL, &asked, " "), " ").to_lowercase();
    let left = replaced(&ONCE_PASSED, &left.replace(&repo, " "), " ");
    let left = match who {
        Some(who) => replaced(&ASKS_THEM, &left.replace(who, " "), " "),
        None => left,
    };
    all(&AROUND).is_some_and(|re| re.replace_all(&left, "").is_empty())
}

#[cfg(test)]
mod tests {
    use super::super::{asks_for_later, card_refusal, once_passed};
    use super::*;

    fn bits(n: u32) -> String {
        format!("https://github.com/acme/bits/pull/{n}")
    }

    /// Which of the first three PRs a click on `answer` merges once its checks have passed.
    fn given(asked: &str, answer: &str) -> Vec<u32> {
        let q = format!(
            "{asked}\n\n- [#1 A]({})\n- [#2 B]({})\n\n#2 合了以后，[#3 C]({}) 要先并好改动才能合。",
            bits(1),
            bits(2),
            bits(3)
        );
        let answer = once_passed(answer).unwrap_or_else(|| answer.to_owned());
        let yes = |n: &u32| card_refusal(&q, &answer, Action::Merge, &bits(*n), None).is_none();
        [1, 2, 3].into_iter().filter(yes).collect()
    }

    #[test]
    fn a_button_that_names_two_prs_counts_for_these() {
        let linked = format!(
            "[bits #1 A]({}) 和 [bits #2 B]({}) 的检查都过了之后，一起合并吗？",
            bits(1),
            bits(2)
        );
        for (asked, answer) in [
            (
                "检查通过后，把 bits 的 #1 和 #2 一起合并吗？",
                "检查都通过后，合并 #1 和 #2",
            ),
            (linked.as_str(), "检查都过了就合并 #1 和 #2"),
            ("bits 的 #1 和 #2 现在一起合并吗？", "合并 #1 和 #2"),
            (
                "在等 Rosa：她看过 bits 的 #1 和 #2 了吗，可以合并了吗？",
                "Rosa 都看过了，合并 #1 和 #2",
            ),
        ] {
            assert_eq!(given(asked, answer), [1, 2], "{asked}");
            assert_eq!(given(asked, "先都不合"), Vec::<u32>::new(), "{asked}");
        }
        for late in [
            "检查通过后，把 bits 的 #1 和 #2 一起合并吗？",
            linked.as_str(),
        ] {
            assert!(asks_for_later(late), "{late}");
        }
        assert!(!asks_for_later("检查都过了，bits 的 #1 和 #2 一起合并吗？"));
    }

    /// Whether the yes has come is looked at beside this (`click_waits`).
    #[test]
    fn a_button_that_waits_for_somebody_counts_for_its_prs() {
        for (asked, answer) in [
            (
                "Selma 还没说行。等 Selma 看过说行、检查也通过后，合并 bits 的 #1 和 #2 吗？",
                "Selma 说行后合并 #1 和 #2",
            ),
            (
                "Marco 还没点头，等 Marco 点头、检查也通过后，合并 #1 和 #2 这两个吗？",
                "Marco 点头后合并 #1 和 #2",
            ),
            (
                "Judith 还没回话，等 Judith 回话同意、检查也通过后，合并 #1 和 #2 这两个吗？",
                "Judith 同意后合并 #1 和 #2",
            ),
            (
                "Judith 放行后合并 #1 和 #2 吗？",
                "Judith 放行后合并 #1 和 #2",
            ),
            (
                "Merge #1 and #2 once Judith agrees?",
                "Merge #1 and #2 once Judith agrees",
            ),
        ] {
            assert_eq!(given(asked, answer), [1, 2], "{asked}");
        }
        // The card waits for somebody else, or for something else too.
        for (asked, answer) in [
            (
                "等 Rosa 点头后，合并 #1 和 #2 吗？",
                "Judith 点头后合并 #1 和 #2",
            ),
            (
                "Judith 点头、发版之后，合并 #1 和 #2 吗？",
                "Judith 点头后合并 #1 和 #2",
            ),
            (
                "Judith 点头后，明天合并 #1 和 #2 吗？",
                "Judith 点头后合并 #1 和 #2",
            ),
        ] {
            assert_eq!(given(asked, answer), Vec::<u32>::new(), "{asked}");
        }
    }

    #[test]
    fn a_question_that_asks_for_more_does_not() {
        for asked in [
            "明天把 bits 的 #1 和 #2 一起合并吗？",
            "Rosa 点头后，把 bits 的 #1 和 #2 一起合并吗？",
            "把 bits 的 #1 和 #2 合成一个再合并吗？",
            "把 bits 的 #1 合并到 #2 吗？",
            "bits 的 #1 和 #2 先不合并，好吗？",
            "发版之后一起合并 bits 的 #1 和 #2 吗？",
            "在等 Rosa：她看过 bits 的 #1 和 #2 了吗，可以合并了吗？",
        ] {
            assert_eq!(given(asked, "合并 #1 和 #2"), Vec::<u32>::new(), "{asked}");
        }
        let waits = "在等 Rosa：她看过 bits 的 #1 和 #2 了吗，可以合并了吗？";
        for answer in [
            "Ines 都看过了，合并 #1 和 #2",
            "Rosa 还没看过，合并 #1 和 #2",
        ] {
            assert_eq!(given(waits, answer), Vec::<u32>::new(), "{answer}");
        }
    }
}

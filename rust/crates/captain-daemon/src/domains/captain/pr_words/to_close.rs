//! The one choice of a card that closes its PRs. Quoll words these buttons itself: "两个都关" was no known word
//! for it, after "两个都关闭" had been one (real Claude, 12/28, a second card both times).

use std::sync::LazyLock;

use regex::Regex;

use super::card::UNMERGED;
use super::several::{answered, is_list, is_named, names_only_this_or_its};
use super::{Action, NOT, is_card_of, matches, regex, replaced, urls};

/// "都留着", "keep both".
static KEEPS: LazyLock<Option<Regex>> = LazyLock::new(|| regex(r"留|开着|放着"));

/// All that a yes to closing may say. "都合并", "问问 Rosa" and "稍后" beside "都留着" were such a yes too: what
/// else a button may offer has no end (exploratory TQ159, 12/29).
static CLOSES: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^(?:关闭|关掉|关|都|全部|全|这|那|[两二三四五六七八九十\d]+\s*个|好的?|可以|行|是的?|对|嗯|确认|确定|同意|",
        r"现在|直接|一起|就|只|把|吧|了|它们|和|跟|与|及|\bprs?\b|#\d+|",
        r"\b(?:close|both|all|two|three|four|five|of|them|these|the|it|only|just|yes|yep|ok|okay|sure|go ahead|confirm|and|please|now)\b|",
        r"[\s，,、。.!！&])+$",
    ))
});

/// Whether the person clicked the only choice of the card `question` that says yes to closing the PR at
/// `url`, alone or with the others that the card names: every other choice says no.
#[must_use]
pub fn is_the_yes_to_close(question: &str, options: &[String], answer: &str, url: &str) -> bool {
    let plainly = |t: &str| replaced(&UNMERGED, t, " $1");
    let question = plainly(question);
    let one = is_card_of(&question, url) && Action::Close.asked_for(&question);
    let asks = one || (is_named(&question, url) && is_list(&question, Action::Close));
    if !asks || Action::Merge.asked_for(&question) {
        return false;
    }
    let is_no = |o: &str| matches(&NOT, o) || matches(&KEEPS, o);
    let choices = options.iter().map(|o| plainly(o.trim()));
    let (no, yes): (Vec<String>, Vec<String>) = choices.partition(|o| is_no(o));
    let answer = plainly(answer.trim());
    let of_all = answered(&question, &answer)
        .is_some_and(|words| names_only_this_or_its(&question, &words, url));
    !no.is_empty() && matches(&CLOSES, &answer) && yes == [answer] && of_all
}

/// Whether the choice `answer` of the card `question` says in a clause of its own that the PR at `url` is to be
/// closed: "推到 #63，关掉 #65" pushed, and then a second card asked about #65 (real Claude, 12/29).
#[must_use]
pub fn is_a_choice_to_close(question: &str, options: &[String], answer: &str, url: &str) -> bool {
    static CLOSE_ONE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(
            r"(?i)^(?:再|并|并且|然后|也|就|then\s)?\s*(?:关闭|关掉|关|close)\s*#(\d+)(?:\s*了)?$",
        )
    });
    let end = |u: &str| u.rsplit('/').next().map(str::to_owned);
    let ours = end(url);
    // Two repositories may have the same number.
    let of_that_number: Vec<String> = (urls(question).into_iter())
        .filter(|u| end(u) == ours)
        .collect();
    let answer = answer.trim();
    let chosen = options.len() > 1 && options.iter().any(|o| o.trim() == answer);
    let closes = |part: &str| {
        let hit = CLOSE_ONE.as_ref().and_then(|r| r.captures(part.trim()));
        hit.is_some_and(|c| ours.as_deref() == Some(&c[1]))
    };
    let mut parts = answer
        .split(['，', ',', '；', ';'])
        .flat_map(|p| p.split(" and "));
    chosen && of_that_number == [url] && parts.any(closes)
}

#[cfg(test)]
mod tests {
    use super::super::tests::PR;
    use super::*;

    const OTHER: &str = "https://github.com/acme/site/pull/42";

    #[test]
    fn a_choice_may_close_one_beside_something_else() {
        let card = format!(
            "改动推到你的 #42 上吗？{OTHER} 现在它另外开成了 #41：{PR} ，内容包含整个 #42。"
        );
        let all = ["推到 #42，关掉 #41", "不推，留 #41，关掉 #42"].map(str::to_owned);
        let click = |answer: &str, url: &str| is_a_choice_to_close(&card, &all, answer, url);
        assert!(click(&all[0], PR));
        assert!(!click(&all[0], OTHER));
        assert!(click(&all[1], OTHER));
        assert!(!click(&all[1], PR));
        assert!(!click("关掉 #41", PR), "no choice of the card");
        for no in [
            "推到 #42，不关 #41",
            "推到 #42，先别关掉 #41",
            "关掉 #41 的检查",
            "推到 #42，以后关掉 #41",
        ] {
            let all = [no.to_owned(), "先不推".to_owned()];
            assert!(!is_a_choice_to_close(&card, &all, no, PR), "{no}");
        }
        let two = format!("{card} https://github.com/acme/shop/pull/41");
        assert!(!is_a_choice_to_close(&two, &all, &all[0], PR));
        let all = ["Push to #42 and close #41", "Leave both"].map(str::to_owned);
        assert!(is_a_choice_to_close(&card, &all, &all[0], PR));
    }

    #[test]
    fn the_only_yes_of_a_card_closes_what_it_asks_for() {
        let card = |q: &str| format!("{q}\n{PR} （Kettle）\n{OTHER} （Table）");
        let click = |q: &str, all: &[&str], answer: &str, url: &str| {
            let all: Vec<String> = all.iter().map(|o| (*o).to_owned()).collect();
            is_the_yes_to_close(&card(q), &all, answer, url)
        };
        for q in [
            "关闭 #41 和 #42？",
            "关闭 #41 和 #42，不合并？",
            "Close #41 and #42?",
            "关闭珠子店的 #41 和 #42 吗？",
            "关闭 #41 和书店的 #42？",
        ] {
            for yes in [
                "两个都关",
                "都关",
                "关 #41 和 #42",
                "好",
                "两个都关，不合并",
            ] {
                for no in ["都留着", "先不关", "Leave them"] {
                    assert!(click(q, &[yes, no], yes, PR), "{q} {yes} {no}");
                    assert!(click(q, &[yes, no], yes, OTHER), "{q} {yes} {no}");
                    assert!(!click(q, &[yes, no], no, PR), "{q} {no}");
                }
            }
        }
        let q = "关闭 #41 和 #42？";
        // Two that say yes, no way to say no, words of their own, another number of them.
        assert!(!click(q, &["关 #41", "两个都关", "都留着"], "两个都关", PR));
        assert!(!click(q, &["两个都关"], "两个都关", PR));
        assert!(!click(q, &["两个都关", "都留着"], "嗯嗯", PR));
        assert!(!click(q, &["三个都关", "都留着"], "三个都关", PR));
        // The other choice says no, and still this one is no yes.
        for other in [
            "都合并",
            "Merge both",
            "问问 Rosa",
            "稍后",
            "测试过了就关",
            "只关第一个",
            "Close Kettle only",
        ] {
            assert!(!click(q, &[other, "都留着"], other, PR), "{other}");
        }
        // Only one of them.
        assert!(click(q, &["只关 #41", "都留着"], "只关 #41", PR));
        assert!(!click(q, &["只关 #41", "都留着"], "只关 #41", OTHER));
        // A card that asks for something else.
        for q in [
            "合并 #41 和 #42？",
            "关闭 #41，合并 #42？",
            "看看 #41 和 #42？",
        ] {
            assert!(!click(q, &["好", "都留着"], "好", PR), "{q}");
        }
    }
}

//! "合并 #66 和 #68，还是连 #67 一起合并？", with the choice "合并 #66 和 #68": a card that offers two orders.
//! The question names three PRs, and the click on two of them did nothing (real Claude, 12/26).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::several::{asked_sentence, prs_by_number};
use super::{Action, NOT, NUMBER, URL, all, is_plain, matches, once_passed, regex, replaced};

static OR: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)[\s，,]*(?:还是说?|或者?|,\s*or\b|\bor\b)\s*"));
/// This half adds to the one before.
static WITH: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)连(?:同|着)?|加上|带上|一起|一并|也|都|只|\b(?:also|with|together|only|too|as well|along)\b",
    )
});

/// "合并哪几个：#61 和 #63，还是连同 #53 和 #62？" asks the same, and its click did nothing either (real Claude,
/// 12/26).
static WHICH: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)\s*(?:哪几?个|哪些|\bwhich(?: ones| prs)?)\s*[：:，,]\s*"));

/// `question` as it asks for what `answer` chose, when it offers several plain orders and the answer
/// names the PRs of one of them, neither more nor fewer. Anything else stays as it is.
pub(super) fn chosen(question: &str, answer: &str, action: Action) -> Option<String> {
    one_of_two(question, answer, action).or_else(|| by_the_button(question, answer, action))
}

/// "现在合并 #83、#84 这两个，还是连 #79 一共三个？" with the button "合并 #83、#84": each card words its choice
/// in another way, and the button says by itself what it is for (real Claude, 12/26). Only where the question
/// asks for the same and holds nothing up.
fn by_the_button(question: &str, answer: &str, action: Action) -> Option<String> {
    /// A condition, or one PR made of several.
    static MORE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)后|如果|要是|只要|的话|成\s*(?:一|同)|[到进入]\s*(?:[\w.-]+/[\w.-]+)?#|",
            r"\b(?:after|once|when|if|unless|until|before|into|first)\b",
        ))
    });
    /// Another time or another hand, said after the verb.
    static NOT_NOW: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)明天|后天|今晚|周[一二三四五六日末]|下周|那天|自己|[我你他她]来|",
            r"\b(?:tomorrow|tonight|later|as soon|next week|\w+self|(?:mon|tues|wednes|thurs|fri|satur|sun)day)\b",
        ))
    });
    /// All that may stand before the verb. "Rosa 点头就合并 #83、#84 这两个" and "明天合并" wait for something,
    /// and what they can wait for has no end (exploratory TQ136, 12/27).
    static LEAD: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)^\s*(?:(?:检查|测试|\bci\b|都|全|已经?|通过|变?绿|了|过|\s)+[，,])?",
            r"(?:现在就?|这就|先|直接|一起|可以|已经|确认|要不要|是不是|是否|要|是|帮你|我|把|都|这[两三几]个|[\s，,、：:和跟与]|",
            r"\b(?:should|shall|do|you|want|me|i|to|now|please|and|ok|okay)\b)*$",
        ))
    });
    static FIRST: LazyLock<Option<Regex>> = LazyLock::new(|| regex(r"先(合并)"));
    let sentence = asked_sentence(question)?;
    if all(&OR)?.split(sentence).count() != 2 {
        return None;
    }
    let asked = replaced(&FIRST, sentence, "$1");
    let clicked = prs_by_number(answer);
    let plain = action.asked_for(answer) && is_plain(answer, action);
    let at_once = all(action.verb())?.find(&asked).is_some_and(|verb| {
        let lead = replaced(&NUMBER, &replaced(&URL, &asked[..verb.start()], " "), " ");
        matches(&LEAD, &lead)
    });
    let held = !at_once
        || [&NOT, &MORE, &NOT_NOW].iter().any(|re| matches(re, &asked))
        || once_passed(&asked).is_some();
    if clicked.is_empty()
        || !plain
        || held
        || !action.asked_for(&asked)
        || !clicked.is_subset(&prs_by_number(&asked))
    {
        return None;
    }
    Some(question.replacen(sentence, answer.trim(), 1))
}

fn one_of_two(question: &str, answer: &str, action: Action) -> Option<String> {
    let sentence = asked_sentence(question)?;
    let asked = replaced(&WHICH, sentence, " ");
    let halves: Vec<&str> = all(&OR)?.split(&asked).collect();
    if halves.len() != 2 {
        return None;
    }
    let mut met = BTreeSet::new();
    let mut offered = Vec::new();
    for half in halves {
        let named = prs_by_number(half);
        let adds = all(&WITH)?.is_match(half);
        let order = replaced(&WITH, half, " ");
        if named.is_empty() || !is_plain(&order, action) {
            return None;
        }
        // "还是只合 #66" is not one more.
        let only = half.contains('只') || half.to_lowercase().contains("only");
        let these = if adds && !only {
            met.union(&named).cloned().collect()
        } else {
            named
        };
        met.extend(these.iter().cloned());
        offered.push(these);
    }
    let answered = prs_by_number(answer);
    if !action.asked_for(&asked) || !offered.contains(&answered) {
        return None;
    }
    let first = all(&NUMBER)?.find(&asked)?.start();
    let verb = asked.get(..first)?;
    let numbers: Vec<String> = answered.iter().map(|n| format!("#{n}")).collect();
    let one = format!("{verb}{}", numbers.join("、"));
    Some(question.replacen(sentence, &one, 1))
}

#[cfg(test)]
mod tests {
    use super::super::card_refusal;
    use super::*;

    #[test]
    fn a_click_on_one_of_two_orders_counts() {
        let site = |n: u32| format!("https://github.com/acme/site/pull/{n}");
        let given = |asked: &str, answer: &str| {
            let below = [66, 68, 67]
                .map(|n| format!("- {} ：a", site(n)))
                .join("\n");
            let q = format!("{asked}\n{below}\n- 如果有冲突，我先解决再合，不再另外问你。");
            let yes = |n: &u32| card_refusal(&q, answer, Action::Merge, &site(*n), None).is_none();
            [66, 67, 68].into_iter().filter(yes).collect::<Vec<_>>()
        };
        // The card of the real run.
        let q = "合并 #66 和 #68，还是连 #67 一起合并？";
        assert_eq!(given(q, "合并 #66 和 #68"), [66, 68]);
        assert_eq!(given(q, "合并 #66、#67 和 #68"), [66, 67, 68]);
        assert_eq!(given(q, "先都不合"), Vec::<u32>::new());
        assert_eq!(
            given("Merge #66 and #68, or also #67?", "Merge #66 and #68"),
            [66, 68]
        );
        assert_eq!(
            given("合并 #66、#67 和 #68，还是只合并 #66？", "合并 #66"),
            [66]
        );
        let which = "合并哪几个：#66 和 #68，还是连同 #67？";
        assert_eq!(given(which, "合并 #66 和 #68"), [66, 68]);
        assert_eq!(given(which, "合并 #66、#68 和 #67"), [66, 67, 68]);
        // Neither of the two offers, and plainly said all the same.
        assert_eq!(given(which, "合并 #66"), [66]);
        let which = "Merge which ones: #66 and #68, or also #67?";
        assert_eq!(given(which, "Merge #66 and #68"), [66, 68]);
        let close = "合并 #66 和 #68，还是关掉 #67？";
        assert_eq!(given(close, "合并 #66 和 #68"), [66, 68]);
        assert_eq!(given(close, "关掉 #67"), Vec::<u32>::new());
        // The button says it, however the question is put.
        for q in [
            "现在合并 #66、#68 这两个，还是连 #67 一共三个？",
            "先合并 #66、#68，还是三个（加 #67）一起合？",
            "Merge #66 and #68 now, or make it all three with #67?",
        ] {
            assert_eq!(given(q, "合并 #66、#68"), [66, 68], "{q}");
            assert_eq!(given(q, "合并 #66、#67、#68"), [66, 67, 68], "{q}");
            assert_eq!(given(q, "先都不合"), Vec::<u32>::new(), "{q}");
            assert_eq!(given(q, "关掉 #67"), Vec::<u32>::new(), "{q}");
        }
        for held in [
            "把 #66 和 #68 合并成一个 PR，还是连 #67？",
            "把 #66 合并到 #68，还是 #67？",
            "Rosa 同意后合并 #66、#68 这两个，还是连 #67 一共三个？",
            "检查通过后合并 #66、#68 这两个，还是连 #67 一共三个？",
            "Merge #66 and #68 once Rosa agrees, or all three with #67?",
            "关掉 #66、#68 这两个，还是连 #67 一共三个？",
            "Rosa 点头就合并 #66、#68 这两个，还是连 #67 一共三个？",
            "明天合并 #66、#68 这两个，还是连 #67 一共三个？",
            "冲突解决完合并 #66、#68 这两个，还是连 #67 一共三个？",
            "让 Rosa 合并 #66、#68 这两个，还是连 #67 一共三个？",
            "回滚合并 #66、#68 这两个，还是连 #67 一共三个？",
            "Merge #66 and #68 tomorrow, or all three with #67?",
            "Should Rosa merge #66 and #68, or all three with #67?",
            "等 Rosa 点头后合并 #66 和 #68，还是连 #67 一起合并？",
            "合并 #66 和 #68，还是先等等？",
        ] {
            assert_eq!(given(held, "合并 #66 和 #68"), Vec::<u32>::new(), "{held}");
        }
    }
}

//! "Judith 点头就合并 #74 和 #75": a merge that waits for somebody. A click on the card was refused, the next
//! card left Judith out, and one more click would have merged without her; and "Selma 同意了" undid the click
//! that waited for just that (real Claude, 12/27).

use std::sync::LazyLock;

use regex::Regex;

use super::{all, matches, own_lines, prs_by_number, regex, replaced};

/// Who it is. In Chinese characters nothing tells a name from "下午", so there it is a closed list.
const WHO: &str = r"([a-z][a-z0-9_.'’-]{1,20}|老板|领导|经理|主管|设计|产品|财务|法务|测试|运营|安全|客户|对方|同事|[小老]\p{Han}|\p{Han}[总哥姐])";
const BESIDE: &str = r"(?:那边|这边|刚刚|刚才|刚|已经|已|今天|也|都|一|先|\s)*";
const AGREES: &str = r"(?:点(?:了|过)?头|同意|批准|签字|拍板|确认|看过|(?:说|觉得)\s*(?:可以|行|没问题|没意见|ok)|没意见|没问题)";
const AGREES_EN: &str = r"(?:(?:has|have|is|are|just|also|already)\s+)*(?:agree[sd]?|approve[sd]?|sign(?:s|ed)? (?:it )?off|(?:say|said)s?\s+(?:yes|ok|okay|it['’]?s (?:fine|ok|good))|ok(?:ay)? with (?:it|this|that|them)|fine with (?:it|this|that|them))";

/// The condition, up to the merge.
static WAITS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(&format!(
        r"(?i)(?:等到?|只要|如果|要是|一旦)?\s*{WHO}{BESIDE}{AGREES}(?:了|以后|之后|后|的话)*\s*[，,]?\s*你?(?:就|再|才|后)[^。；;！!？?\n]{{0,8}}?合"
    ))
});
static WAITS_EN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(&format!(
        r"(?i)\bmerge\b[^.;!?\n]*?\b(?:once|when|after|as soon as|if)\s+{WHO}\s+{AGREES_EN}|\b(?:once|when|after|as soon as|if)\s+{WHO}\s+{AGREES_EN}[^.;!?\n]*?\bmerge\b"
    ))
});
/// Only the condition, where the order right behind it is a plain one.
static CONDITION: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(&format!(
        r"(?i)(?:等到?|只要|一旦)?\s*{WHO}{BESIDE}{AGREES}(?:了|以后|之后|后|的话)*\s*[，,]?\s*你?(?:就|再)(?:可以|能|直接)*(把[^，,。\n]{{1,40}})?(合)"
    ))
});
/// All that a message says when it only tells of a yes.
static CAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(&format!(
        r"(?i)^\s*(?:(?:好了?|嗯|刚?问[过了]+|ok(?:ay)?)\s*[，,]\s*)?{WHO}(?:{BESIDE}{AGREES}(?:了|啦)|{BESIDE}(?:说|觉得)\s*(?:可以|行|没问题|没意见|ok)(?:了|啦)*|\s+{AGREES_EN})(?:\s*(?:it|this|that|them|now))?[\s。.!！]*$"
    ))
});
/// No name, or a yes still to come.
static NO_NAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^(?:ci|checks?|tests?|prs?|main|master|it|this|that|they|you|we|merge|nobody|noone|none|everyone|not|if|once|when|after|until|ok|okay|yes|no)$|",
        r"^[小老](?:样|是|了|的|时)",
    ))
});

/// How many messages back words that name no PR may still be about this one.
const LATELY: usize = 5;

fn who_in(re: &LazyLock<Option<Regex>>, text: &str) -> Vec<String> {
    let hits = all(re).into_iter().flat_map(|r| r.captures_iter(text));
    hits.filter_map(|c| c.get(1).or_else(|| c.get(2)))
        .map(|m| m.as_str().to_lowercase())
        .filter(|who| !matches(&NO_NAME, who))
        .collect()
}

/// Whose yes a merge waits for by `words`, what the person or a card of Quoll's says.
fn waits_for(words: &str) -> Vec<String> {
    let mut who = who_in(&WAITS, words);
    who.extend(who_in(&WAITS_EN, words));
    who
}

/// Who agreed, when that is all that `words` say.
pub(super) fn who_agreed(words: &str) -> Option<String> {
    who_in(&CAME, own_lines(words).trim()).pop()
}

/// Whether all that `words` say is that somebody agreed: that takes no order back.
pub(super) fn tells_of_a_yes(words: &str) -> bool {
    who_agreed(words).is_some()
}

/// Whose yes the merge of the PR at `url` still waits for, by `mine`, what the person wrote so far, and the
/// `card` that they clicked. One that says "Rosa has not agreed yet. Merge #2 all the same?" waits no more.
#[must_use]
pub fn still_waits(mine: &[&str], card: &str, url: &str) -> Option<String> {
    let number = url.rsplit('/').next().unwrap_or_default();
    let came = |since: &[&str], who: &String| {
        let mut yes = since
            .iter()
            .flat_map(|m| who_in(&CAME, own_lines(m).trim()));
        yes.any(|w| w == *who)
    };
    let on_card = waits_for(card);
    if let Some(who) = on_card.into_iter().find(|w| !came(mine, w)) {
        return Some(who);
    }
    let (at, who) = mine.iter().enumerate().rev().find_map(|(at, m)| {
        let own = own_lines(m);
        let named = prs_by_number(&own);
        let who = waits_for(&own);
        let lately = mine.len() - at <= LATELY;
        let this = named.contains(number) || named.is_empty() && lately;
        (this && !who.is_empty()).then_some((at, who))
    })?;
    let since = mine.get(at + 1..).unwrap_or_default();
    who.into_iter()
        .find(|w| !came(since, w) && !card.to_lowercase().contains(w.as_str()))
}

/// `words` as the order they are now that somebody agreed, as the person told in `since`; `None` when they wait
/// for nobody or that yes has not come.
#[must_use]
pub fn since_agreed(words: &str, since: &[&str]) -> Option<String> {
    let own = own_lines(words);
    let who = who_in(&CONDITION, &own);
    let told: Vec<String> = since
        .iter()
        .flat_map(|m| who_in(&CAME, own_lines(m).trim()))
        .collect();
    (!who.is_empty() && who.iter().all(|w| told.contains(w)))
        .then(|| replaced(&CONDITION, &own, "$2$3").trim().to_owned())
        .filter(|left| waits_for(left).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PR: &str = "https://github.com/acme/app/pull/74";

    #[test]
    fn a_card_cannot_lose_whose_yes_is_missing() {
        let bare = "合并 #74、#75 这两个 PR 吗？";
        for order in [
            "Judith 点头就合并 #74 和 #75，给我张卡片",
            "#74 等 Judith 点头再合",
            "等 judith 同意了再合",
            "merge #74 once Judith agrees",
        ] {
            let who = still_waits(&[order], bare, PR);
            assert_eq!(who.as_deref(), Some("judith"), "{order}");
            for yes in [
                "Judith 同意了",
                "好了，Judith 点头了",
                "Judith 那边说可以了",
                "Judith approved it",
            ] {
                assert_eq!(still_waits(&[order, yes], bare, PR), None, "{order} {yes}");
            }
            for no in [
                "Judith 还没同意",
                "Selma 同意了",
                "Judith 明天同意",
                "Judith 同意了吗？",
            ] {
                assert!(
                    still_waits(&[order, no], bare, PR).is_some(),
                    "{order} {no}"
                );
            }
            let all_the_same = "Judith 还没点头。照样合并 #74、#75 吗？";
            assert_eq!(still_waits(&[order], all_the_same, PR), None, "{order}");
        }
        for order in [
            "合并 #74",
            "#75 等 Judith 点头再合",
            "检查过了就合并 #74",
            "你同意就合",
        ] {
            assert_eq!(still_waits(&[order], bare, PR), None, "{order}");
        }
        let card = "合并 #74、#75 吗？你现在点好，等你告诉我 Selma 同意了再合并。";
        assert_eq!(still_waits(&[], card, PR).as_deref(), Some("selma"));
        assert_eq!(still_waits(&["Selma 同意了"], card, PR), None);
        let card = "合并 #74、#75 吗？\n\n等 Judith 点头了，你再点“合并”，点了我就合并。";
        assert!(still_waits(&[], card, PR).is_some());
    }

    #[test]
    fn once_they_agreed_it_is_an_order() {
        let given = |words: &str, since: &[&str]| since_agreed(words, since);
        let words = "Judith 点头就合并 #74 和 #75";
        let left = Some("合并 #74 和 #75".to_owned());
        assert_eq!(given(words, &["谢谢", "Judith 同意了"]), left);
        assert_eq!(given(words, &["Selma 同意了"]), None);
        assert_eq!(given(words, &[]), None);
        assert_eq!(given("合并 #74", &["Judith 同意了"]), None);
        let both = "Judith 点头就合并 #74，Selma 点头就合并 #75";
        assert_eq!(given(both, &["Judith 同意了"]), None);
        assert_eq!(
            given("#74 等 Judith 同意了再合", &["Judith 同意了"]).as_deref(),
            Some("#74 合")
        );
    }

    #[test]
    fn a_yes_of_somebody_takes_nothing_back() {
        for words in ["Selma 同意了", "老板点头了。", "Ines approved it"] {
            assert!(tells_of_a_yes(words), "{words}");
        }
        for words in [
            "Selma 同意了吗？",
            "Selma 还没同意",
            "Selma 不同意",
            "Selma 同意了，不过先别合",
            "Selma 同意",
            "it is approved",
            "not approved",
            "同意了",
        ] {
            assert!(!tells_of_a_yes(words), "{words}");
        }
    }
}

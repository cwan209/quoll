//! "Judith 点头就合并 #74 和 #75": a merge that waits for somebody. A click on the card was refused, the next
//! card left Judith out, and one more click would have merged without her; and "Selma 同意了" undid the click
//! that waited for just that (real Claude, 12/27).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::ranges::in_full;
use super::several::count_beside;
use super::{all, matches, own_lines, prs_by_number, regex, replaced};

/// Who it is. In Chinese characters nothing tells a name from "下午", so there it is a closed list. "测试没问题就合"
/// is about the tests: what a department says takes a verb of persons.
const WHO: &str = r"([a-z][a-z0-9_.'’-]{1,20}|老板|领导|经理|主管|设计|产品|财务|法务|测试|运营|安全|客户|对方|同事|[小老]\p{Han}|\p{Han}[总哥姐])";
/// "Judith 和 Rosa 都同意": both.
const AND: &str = r"(?:\s*(?:和|跟|与|、|&|\band\b)\s*)";
const BESIDE: &str = r"(?:那边|这边|刚刚|刚才|刚|已经|已|今天|也|都|一|先|\s)*";
const AGREES: &str = r"(?:点(?:了|过|个)?头|同意|批准?|放行|签字|拍板|答应|确认|(?:说|觉得)\s*(?:可以|行|好|没问题|没意见|ok)|没意见|(?:那边|这边)\s*没问题|ok\b)";
/// Not a yes: "等 Judith 同意再合" goes on waiting after "Judith 看过了".
const LOOKS: &str = r"(?:看|审|review\s*)(?:完|过|好|一下)|回(?:复|话)?";
const AGREES_EN: &str = r"(?:(?:has|have|is|are|just|also|already|both|gives?|gave|given)\s+)*(?:agree[sd]?|approve[sd]?|sign(?:s|ed)? (?:it )?off|(?:say|said)s?\s+(?:yes|ok|okay|it['’]?s (?:fine|ok|good))|(?:ok(?:ay)?|fine|happy)(?: with (?:it|this|that|them))?|(?:the|her|his|their) (?:ok(?:ay)?|yes|approval|go))\b";
const LOOKS_EN: &str = r"(?:(?:has|have|is|are|just|also|already|both)\s+)*(?:review(?:s|ed)?|look(?:s|ed)? at|read|seen)\b";
/// "Carla 回了，没问题，两个都行".
const EACH: &str = r"(?:[这那]?(?:[两俩二三四五六七八九十]|\d)\s*个?|这些|都|全部?)";
/// Between the yes and the merge.
const THEN: &str = r"\s*(?:了|以后|之后|后|的话)*\s*[，,]?\s*你?(?:就|再|才|后)";

/// The condition, up to the merge.
static WAITS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(&format!(
        r"(?i)(?:等到?|只要|如果|要是|一旦)?\s*(?:{WHO}{AND})?{WHO}{BESIDE}(?:没有?\s*)?(?:{AGREES}|{LOOKS}){THEN}[^。；;！!？?\n]{{0,8}}?(?:合|进\s*(?:#|main|trunk|develop|主))"
    ))
});
/// "先问 Judith，她同意就合".
static ASKED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(&format!(
        r"(?i)(?:等|问|找)(?:一下|问|下|一)?\s*{WHO}[^。；;！!？?\n]{{0,8}}[，,][^。；;！!？?\n]{{0,6}}?(?:{AGREES}|{LOOKS}){THEN}[^。；;！!？?\n]{{0,8}}?合"
    ))
});
static WAITS_EN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let when = r"\b(?:once|when|after|as soon as|if|until|unless)";
    let yes = format!(r"\s+(?:{WHO}{AND})?{WHO}\s+(?:{AGREES_EN}|{LOOKS_EN})");
    regex(&format!(
        r"(?i)\bmerge\b[^.;!?\n]*?{when}\s+(?:it|this|that)(?:\s+is|['’]?s)\s+(?:ok(?:ay)?|fine) with {WHO}|\bmerge\b[^.;!?\n]*?{when}{yes}|{when}{yes}[^.;!?\n]*?\bmerge\b|\bwait for {WHO}[^.;!?\n]*?\bmerge\b"
    ))
});
/// Only the condition, where the order right behind it is a plain one.
static CONDITION: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(&format!(
        r"(?i)(?:等到?|只要|一旦)?\s*(?:{WHO}{AND})?{WHO}{BESIDE}(?:{AGREES}|{LOOKS})\s*(?:了|以后|之后|后|的话)*\s*[，,]?\s*你?(?:就|再)(?:可以|能|直接)*(?P<what>把[^，,。\n]{{1,40}})?(?P<merge>合)"
    ))
});
/// All that a message says when it only tells of a yes.
static CAME: LazyLock<Option<Regex>> = LazyLock::new(|| regex(&only(AGREES, AGREES_EN)));
/// Or that somebody looked at it.
static LOOKED: LazyLock<Option<Regex>> = LazyLock::new(|| regex(&only(LOOKS, LOOKS_EN)));

fn only(zh: &str, en: &str) -> String {
    format!(
        r"(?i)^\s*(?:(?:好了?|嗯|刚?问[过了]+|ok(?:ay)?)\s*[，,]\s*)?(?:{WHO}{AND})?{WHO}(?:{BESIDE}(?:{zh})\s*(?:了|啦)|{BESIDE}(?:(?:{LOOKS})\s*了?|回我了?|(?:跟我|和我)?说|告诉我)\s*[，,：:]?\s*(?:说|觉得)?\s*(?:{EACH}都\s*)?(?:可以|行|没问题|没意见|ok)(?:了|啦|的)*|{BESIDE}(?:说|觉得)\s*(?:可以|行|没问题|没意见|ok)(?:了|啦)*|\s+{en})(?:\s*(?:it|this|that|them|now))?(?:\s*[，,]\s*{EACH}都?\s*(?:可以|行|没问题|没意见|ok|同意)(?:了|啦|的)*)?[\s。.!！]*$"
    )
}
/// What a card says of the yes of somebody it names.
static OF_THE_YES: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(&format!("(?i){AGREES}|{AGREES_EN}|没回|没看")));
static LOOK: LazyLock<Option<Regex>> = LazyLock::new(|| regex(&format!("(?i){LOOKS}|{LOOKS_EN}")));
/// A card that asks to go on without them.
static ALL_THE_SAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)照样|不(?:再)?等|\b(?:all the same|anyway|regardless|without (?:waiting|them|her|him))\b",
    )
});
/// "我会等 Judith 点头": a card may say so beside its question.
static CARD_WAITS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(&format!(
        r"(?i)(?:会|就|先|再)等到?\s*{WHO}{BESIDE}(?:{AGREES}|{LOOKS})|\bwait (?:for|until) {WHO}"
    ))
});
/// What may follow a yes: the order itself.
static THEN_MERGE_IT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)\s*[，,。.;；]\s*(?:那|你|就|可以|直接)*(?:合(?:并|了|掉)?吧?|(?:please )?merge (?:it|them)(?: now)?|go ahead)[\s。.!！]*$",
    )
});
/// No name, or a yes still to come.
static NO_NAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^(?:(?:.*[-_])?(?:ci|checks?|tests?|build|lint|mini|staging|preview)|prs?|main|master|trunk|develop|(?:it|this|that)(?:['’]?s)?|they|everything|all|things|others?|both|code|diff|branch|changes?|pipeline|you|we|merge|nobody|noone|none|everyone|not|who|prod(?:uction)?|deploy|release|e2e|api|ui|db|docs?|readme|demo|safari|chrome|firefox|ios|android|windows|linux|mac(?:os)?|if|once|when|after|until|ok|okay|yes|no)$|",
        r"^[小老](?:样|是|了|的|时)",
    ))
});

/// How many messages back words that name no PR may still be about this one.
const LATELY: usize = 5;

/// Somebody a merge waits for, and whether it is enough that they look at it.
#[derive(Debug, PartialEq, Eq)]
struct Whose {
    who: String,
    looks: bool,
}

fn who_in(re: &LazyLock<Option<Regex>>, text: &str) -> Vec<Whose> {
    let Some(re) = all(re) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for hit in re.captures_iter(text) {
        let looks = matches(&LOOK, &hit[0]);
        // The groups with a name are no person.
        let names = re.capture_names().zip(hit.iter()).skip(1);
        let names = names.filter_map(|(name, m)| m.filter(|_| name.is_none()));
        for m in names.filter(|m| !matches(&NO_NAME, m.as_str())) {
            let who = m.as_str().to_lowercase();
            found.push(Whose { who, looks });
        }
    }
    found
}

/// Whose yes a merge waits for by `words`, what the person or a card of Quoll's says.
fn waits_for(words: &str) -> Vec<Whose> {
    [&WAITS, &ASKED, &WAITS_EN]
        .iter()
        .flat_map(|re| who_in(re, words))
        .collect()
}

/// Whether `words` say that something waits for somebody's yes.
pub(super) fn waits_for_somebody(words: &str) -> bool {
    !waits_for(words).is_empty()
}

/// Who agreed or looked at it, when that is all that `words` say.
pub(super) fn who_agreed(words: &str) -> Option<String> {
    let own = own_lines(words);
    let told = [&CAME, &LOOKED].into_iter();
    told.flat_map(|re| who_in(re, own.trim()))
        .map(|w| w.who)
        .last()
}

/// "Marco 点头后合并 #65 和 #66", the button of a card that is clicked in advance.
static ON_BUTTON: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(&format!(
        r"(?i)^\s*(?:等到?|只要|一旦)?\s*(?:{WHO}{AND})?{WHO}{BESIDE}(?:{AGREES}|{LOOKS})\s*了?\s*(?:(?:以后|之后|后|的话)\s*[，,]?\s*(?:就|再)?|[，,]?\s*(?:就|再))\s*(?P<rest>合.*)$"
    ))
});
static ON_BUTTON_EN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(&format!(
        r"(?i)^\s*(?P<rest>merge\b.*?)\s+(?:once|when|after)\s+(?:{WHO}{AND})?{WHO}\s+(?:{AGREES_EN}|{LOOKS_EN})\s*$"
    ))
});
/// What a question says of somebody it waits for.
static IN_QUESTION: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let yes = format!(r"(?:(?:{AGREES}|{LOOKS})[、，,\s]*)+");
    regex(&format!(
        r"(?i)(?:{WHO}{AND})?{WHO}{BESIDE}还?没有?\s*{yes}|(?:在?等到?)?\s*(?:{WHO}{AND})?{WHO}{BESIDE}{yes}(?:了|以后|之后|后|的话)*|\b(?:once|when|after)\s+(?:{WHO}{AND})?{WHO}\s+(?:{AGREES_EN}|{LOOKS_EN})"
    ))
});

/// Whom the click on the button `answer` waits for, and the order without that.
fn on_button(answer: &str) -> Option<(Vec<Whose>, String)> {
    let hit = [&ON_BUTTON, &ON_BUTTON_EN]
        .into_iter()
        .find_map(|re| all(re)?.captures(answer))?;
    let rest = hit.name("rest")?.as_str().to_owned();
    let names = hit.iter().skip(1).flatten().count() - 1;
    let whose = [&ON_BUTTON, &ON_BUTTON_EN].map(|re| who_in(re, answer));
    let whose: Vec<Whose> = whose.into_iter().flatten().collect();
    // Somebody it cannot tell for a person is no condition that could be kept.
    (names > 0 && whose.len() == names).then_some((whose, rest))
}

/// The card `question` and the click `answer` without the somebody that both wait for. Whether that yes has
/// come is for [`still_waits`] to say, which has the click too.
pub(super) fn without_the_wait(question: &str, answer: &str) -> Option<(String, String)> {
    let (whose, rest) = on_button(answer)?;
    let same = |hit: &regex::Captures<'_>| {
        let mut names = hit
            .iter()
            .skip(1)
            .flatten()
            .map(|m| m.as_str().to_lowercase());
        names.all(|n| whose.iter().any(|w| w.who == n))
    };
    let question = all(&IN_QUESTION)?.replace_all(question, |hit: &regex::Captures<'_>| {
        if same(hit) { " " } else { &hit[0] }.to_owned()
    });
    Some((question.into_owned(), rest))
}

/// Whether all that `words` say is that somebody agreed: that takes no order back.
pub(super) fn tells_of_a_yes(words: &str) -> bool {
    who_agreed(words).is_some()
}

/// The same of the PR at `url`, when a "but" about another one follows.
pub(super) fn tells_of_a_yes_for(words: &str, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    tells_of_a_yes(&without_but(&own_lines(words), number))
}

/// `own` without what it ends with about other PRs than `number`: "Wim 说可以，不过 #32 里打扫那句要先改" held up
/// #31 as well (real Claude, 12/27). Only that the other one needs work, or has no yes, is left out: "不过 #32
/// 要先进" is about both.
fn without_but(own: &str, number: &str) -> String {
    static BUT: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(
            r"(?i)^(?P<yes>[^，,。；;！!？?\n]+)[，,。；;]\s*(?:不过|但是?|只是|就是|\bbut\b)?\s*(?P<but>#\d+[^，,。；;！!？?\n#]*)[\s。.!！]*$",
        )
    });
    static NOT_READY: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)(?:要|得|需要|必须|应该)\s*(?:他|你|我)?(?:先|再|重新)*\s*(?:改|修|补|调整|重写|重做|返工)(?:一?下|一改|好|完|掉)?$|",
            r"(?:没(?:有)?(?:同意|批准?|点头|看)(?:过|完)?|不行|不同意|有(?:点|个|些)?问题)$|",
            r"\b(?:needs?|requires?|wants?|could use)\s+(?:(?:an?|some|more|another|small|few)\s+)*(?:changes?|fix(?:es)?|rework|work|edits?|updates?)$",
        ))
    });
    static OF_ALL: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(
            r"(?i)都|全|一起|一块|[它再才等合]|其[他它余]|\b(?:both|all|together|then|they|them|merge|wait|first)\b",
        )
    });
    // "#30 到 32" is of #31 as well.
    let own = in_full(own, &BTreeSet::from([format!("/{number}")]));
    let hit = all(&BUT).and_then(|re| re.captures(own.trim()));
    let yes = hit.filter(|c| {
        let but = c["but"].trim_end_matches(['.', ' ']);
        matches(&NOT_READY, but) && !matches(&OF_ALL, but) && !prs_by_number(but).contains(number)
    });
    yes.map_or_else(|| own.clone(), |c| c["yes"].to_owned())
}

/// Whether the yes in `words` counts as many PRs as `mine`, all that the person wrote, name beside that
/// somebody. "两个都行" with three that wait leaves open which two; a message that counts nothing is fine.
#[must_use]
pub fn counts_right(words: &str, mine: &[&str]) -> bool {
    let own = own_lines(words);
    let (Some(who), Some((_, n))) = (who_agreed(words), count_beside(&own)) else {
        return true;
    };
    let of_them = mine.iter().map(|m| own_lines(m));
    let of_them = of_them.filter(|m| m.to_lowercase().contains(&who));
    let named: BTreeSet<String> = of_them.flat_map(|m| prs_by_number(&m)).collect();
    named.len() == n
}

/// Whether what `w` waits for has come for the PR `number` by one of `since`, what the person wrote after it.
/// "Judith 同意了 #75" says nothing of #74.
fn came(since: &[&str], w: &Whose, number: &str) -> bool {
    since.iter().any(|m| {
        let mut own = without_but(&own_lines(m), number);
        if prs_by_number(&own).contains(number) {
            own = own.replace(&format!("#{number}"), "");
        }
        let own = replaced(&THEN_MERGE_IT, own.trim(), "");
        let told = |re| who_in(re, own.trim()).iter().any(|t| t.who == w.who);
        told(&CAME) || w.looks && told(&LOOKED)
    })
}

/// Whether the person makes the merge of the PR at `url` wait for somebody in `text`, a message or a click.
#[must_use]
pub fn sets_a_wait(text: &str, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    let own = own_lines(text);
    let named = prs_by_number(&own);
    let waits = !waits_for(&own).is_empty()
        || !who_in(&CONDITION, &own).is_empty()
        || on_button(text).is_some();
    waits && (named.is_empty() || named.contains(number))
}

/// Whose yes the click on the button `answer` still waits for, by what they wrote `since` the card was asked.
#[must_use]
pub fn click_waits(answer: &str, since: &[&str], url: &str) -> Option<String> {
    let number = url.rsplit('/').next().unwrap_or_default();
    let (whose, _) = on_button(answer)?;
    let missing = whose.into_iter().find(|w| !came(since, w, number));
    missing.map(|w| w.who)
}

/// Whose yes the merge of the PR at `url` still waits for, by `mine`, what the person wrote so far, and the
/// `card` that they clicked, with what they wrote `since` it was asked. One that says "Rosa has not agreed yet.
/// Merge #2 all the same?" waits no more.
#[must_use]
pub fn still_waits(mine: &[&str], (card, since): (&str, &[&str]), url: &str) -> Option<String> {
    let number = url.rsplit('/').next().unwrap_or_default();
    if matches(&ALL_THE_SAME, card) {
        return None;
    }
    let mut on_card = waits_for(card);
    on_card.extend(who_in(&CARD_WAITS, card));
    // A yes from before the card was for another PR: the card would not wait for it.
    if let Some(w) = on_card.into_iter().find(|w| !came(since, w, number)) {
        return Some(w.who);
    }
    let (at, whose) = mine.iter().enumerate().rev().find_map(|(at, m)| {
        let own = own_lines(m);
        let named = prs_by_number(&own);
        let whose = waits_for(&own);
        let lately = mine.len() - at <= LATELY;
        let this = named.contains(number) || named.is_empty() && lately;
        (this && !whose.is_empty()).then_some((at, whose))
    })?;
    let since = mine.get(at + 1..).unwrap_or_default();
    // "Judith 提的意见都改好了" names her too, and says nothing of her yes.
    let told_on_card = |w: &Whose| {
        let mut sentences = card.split(['。', '；', ';', '！', '!', '？', '?', '\n']);
        sentences.any(|s| {
            let of_it = matches(&OF_THE_YES, s) || w.looks && matches(&LOOK, s);
            of_it && s.to_lowercase().contains(&w.who)
        })
    };
    whose
        .into_iter()
        .find(|w| !came(since, w, number) && !told_on_card(w))
        .map(|w| w.who)
}

/// `words` as the order for the PR at `url` that they are now that somebody agreed, as the person told in `since`; `None` when they wait
/// for nobody or that yes has not come.
#[must_use]
pub fn since_agreed(words: &str, since: &[&str], url: &str) -> Option<String> {
    let number = url.rsplit('/').next().unwrap_or_default();
    let own = own_lines(words);
    let whose = who_in(&CONDITION, &own);
    (!whose.is_empty() && whose.iter().all(|w| came(since, w, number)))
        .then(|| {
            replaced(&CONDITION, &own, "${what}${merge}")
                .trim()
                .to_owned()
        })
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
            let who = still_waits(&[order], (bare, &[]), PR);
            assert_eq!(who.as_deref(), Some("judith"), "{order}");
            for yes in [
                "Judith 同意了",
                "好了，Judith 点头了",
                "Judith 那边说可以了",
                "Judith approved it",
            ] {
                assert_eq!(
                    still_waits(&[order, yes], (bare, &[]), PR),
                    None,
                    "{order} {yes}"
                );
            }
            for no in [
                "Judith 还没同意",
                "Selma 同意了",
                "Judith 明天同意",
                "Judith 同意了吗？",
            ] {
                assert!(
                    still_waits(&[order, no], (bare, &[]), PR).is_some(),
                    "{order} {no}"
                );
            }
            let all_the_same = "Judith 还没点头。照样合并 #74、#75 吗？";
            assert_eq!(
                still_waits(&[order], (all_the_same, &[]), PR),
                None,
                "{order}"
            );
        }
        for order in [
            "合并 #74",
            "#75 等 Judith 点头再合",
            "检查过了就合并 #74",
            "你同意就合",
        ] {
            assert_eq!(still_waits(&[order], (bare, &[]), PR), None, "{order}");
        }
        let card = "合并 #74、#75 吗？你现在点好，等你告诉我 Selma 同意了再合并。";
        assert_eq!(still_waits(&[], (card, &[]), PR).as_deref(), Some("selma"));
        assert_eq!(
            still_waits(&["Selma 同意了"], (card, &["Selma 同意了"]), PR),
            None
        );
        // Said before the card: it was about another PR.
        assert!(still_waits(&["Selma 同意了"], (card, &[]), PR).is_some());
        let card = "合并 #74、#75 吗？\n\n等 Judith 点头了，你再点“合并”，点了我就合并。";
        assert!(still_waits(&[], (card, &[]), PR).is_some());
    }

    #[test]
    fn once_they_agreed_it_is_an_order() {
        let given = |words: &str, since: &[&str]| since_agreed(words, since, PR);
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

    /// Round 29 (12/27): clicked in advance, and lost once the yes had come.
    #[test]
    fn a_click_in_advance_waits_for_the_name_on_its_button() {
        let waits = |button: &str, since: &[&str]| click_waits(button, since, PR);
        for (button, yes) in [
            ("Selma 说行后合并 #74 和 #75", "Selma 看完了，没意见"),
            ("Marco 点头后合并 #74 和 #75", "Marco 那边 OK 了"),
            ("Judith 放行后合并 #74 和 #75", "Judith 刚回我：可以"),
            ("Merge #74 and #75 once Judith agrees", "Judith approved it"),
        ] {
            assert!(waits(button, &[]).is_some(), "{button}");
            assert!(waits(button, &["Rosa 同意了"]).is_some(), "{button}");
            assert_eq!(waits(button, &[yes]), None, "{button}");
        }
        let both = "Judith 和 Rosa 都点头后合并 #74";
        assert_eq!(waits(both, &["Judith 同意了"]).as_deref(), Some("rosa"));
        assert_eq!(waits(both, &["Judith 同意了", "Rosa 同意了"]), None);
        for no in [
            "Judith 刚回我：不可以",
            "Judith 说不行，得先改",
            "Judith 看完了，有意见",
            "Judith 回我说可以吗？",
            "Judith 看完了，没意见，不过先别合",
        ] {
            assert!(waits("Judith 放行后合并 #74", &[no]).is_some(), "{no}");
        }
    }

    /// Round 30 (12/27): two needless cards.
    #[test]
    fn a_yes_may_count_them_or_leave_another_one_out() {
        let waits = |button: &str, yes: &str, url: &str| click_waits(button, &[yes], url).is_some();
        let other = "https://github.com/acme/app/pull/75";
        for yes in [
            "Carla 回了，没问题，两个都行",
            "Carla 说两个都可以",
            "Carla 同意了，都行",
        ] {
            assert!(!waits("Carla 点头后合并 #74", yes, PR), "{yes}");
        }
        for no in [
            "Carla 回了，两个都不行",
            "Carla 回了，两个都行吗？",
            "Carla 回了",
        ] {
            assert!(waits("Carla 点头后合并 #74", no, PR), "{no}");
        }
        let but = "Wim 说可以，不过 #75 里打扫那句要先改";
        assert!(!waits("Wim 同意后合并 #74", but, PR));
        assert!(waits("Wim 同意后合并 #75", but, other));
        for but in [
            "Wim 同意了，#75 他还没看",
            "Wim said yes, but #75 needs a change",
        ] {
            assert!(!waits("Wim 同意后合并 #74", but, PR), "{but}");
        }
        assert!(tells_of_a_yes_for(but, PR) && !tells_of_a_yes_for(but, other));
        for no in [
            "Wim 说可以，不过 #75 改完再一起合",
            "Wim 说可以，不过 #75 改好才能合 #74",
            "Wim 说可以，不过 #75 要改，都先放着",
            "Wim 说可以，不过先别合",
            "Wim 还没看，不过 #75 可以合",
            // #75 is to go first, so #74 may not go now.
            "Wim 说可以，不过 #75 要先进",
            "Wim 说可以，不过 #75 得先上",
            "Wim 说可以，不过 #75 是前提",
            "Wim said yes, but #75 has to go in before",
            "Wim 说可以，不过 #73 到 75 要先改",
        ] {
            assert!(waits("Wim 同意后合并 #74", no, PR), "{no}");
        }
        let two = "#74、#75 等 Carla 点头再合";
        let yes = "Carla 回了，没问题，两个都行";
        assert!(counts_right(yes, &[two, yes]));
        assert!(!counts_right(yes, &[two, "#76 也等 Carla", yes]));
        assert!(counts_right("Carla 同意了", &[two]));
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

    /// Round 97 (12/27): each of the first was forgotten by the next card, the others are about no person.
    #[test]
    fn whom_it_waits_for_is_said_in_many_ways() {
        let who = |words: &str| still_waits(&[words], ("合并 #74 吗？", &[]), PR);
        for words in [
            "Judith 批了就合并 #74",
            "Judith OK 了就合并 #74",
            "Judith 点个头就合并 #74",
            "Judith 审完再合 #74",
            "Judith 没点头就别合 #74",
            "先问下 Judith，她同意就合并 #74",
            "Judith 那边没问题就合并 #74",
            "Judith 和 Rosa 都同意就合并 #74",
            "merge #74 after Judith reviews it",
            "merge #74 once Judith gives the ok",
            "merge #74 if it's ok with Judith",
            "wait for Judith, then merge #74",
            "don't merge #74 until Judith agrees",
        ] {
            assert_eq!(who(words).as_deref(), Some("judith"), "{words}");
        }
        for words in [
            "测试没问题就合并 #74",
            "设计没问题就合并 #74",
            "staging 没问题就合并 #74",
            "#74 的 README 没问题就合",
            "e2e-tests ok 就合并 #74",
            "merge #74 if everything is ok",
            "Judith 看过了，合并 #74",
        ] {
            assert_eq!(who(words), None, "{words}");
        }
    }

    #[test]
    fn which_yes_and_which_card_end_it() {
        let order = "#74 等 Judith 点头再合";
        let bare = ("合并 #74 吗？", [].as_slice());
        for yes in [
            "Judith 同意了 #74",
            "Judith 点头了，合吧",
            "Judith gave the ok, merge it",
        ] {
            assert_eq!(still_waits(&[order, yes], bare, PR), None, "{yes}");
        }
        for no in [
            "Judith 同意了 #75",
            "Judith 看过了",
            "Judith 点头了，先别合",
        ] {
            assert!(still_waits(&[order, no], bare, PR).is_some(), "{no}");
        }
        let looks = "Judith 看完再合 #74";
        assert_eq!(still_waits(&[looks, "Judith 看过了"], bare, PR), None);
        let on = |card: &str| still_waits(&[order], (card, &[]), PR);
        for card in [
            "合并 #74 吗？Judith 提的意见都改好了。",
            "合并 #74 吗？Judith 提的意见都回复了。",
            "合并 #74 吗？我会等 Judith 点头。",
        ] {
            assert!(on(card).is_some(), "{card}");
        }
        for card in [
            "不等 Judith 了，现在合并 #74 吗？",
            "你说过等 Judith 点头再合，TA 还没点头。照样合并 #74 吗？",
            "Judith 在 GitHub 上批准了 #74。合并 #74 吗？",
            "Merge #74 without waiting for Judith?",
        ] {
            assert_eq!(on(card), None, "{card}");
        }
    }
}

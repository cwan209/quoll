//! A message about other PRs, sent right after an order for this one.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::both::numbers;
use super::corrected::is_same_too;
use super::ranges::in_full;
use super::waits_for::{tells_of_a_yes, tells_of_a_yes_for, waits_for_somebody};
use super::{
    Action, NOT, PRAISE, all, is_plain, matches, once_passed, own_lines, regex, takes_back, without,
};

/// "The others", "all", or a wait: a message with one of them is not only about the PRs it names.
static BEYOND: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)其[他它余]|剩|都|全|所有|每|再|后|只|改成|换成|",
        r"\b(?:others?|rest|all|both|every(?:thing)?|any|first|before|after|then|until|only|just|instead)\b",
    ))
});

/// "#3 的标题改短一点", "#4 检查过了吗": a wish or a question about what belongs to another PR.
static OF_IT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^\s*(?:把\s*)?(?:[\w.-]+/[\w.-]+)?#\d+\s*的?\s*(?:标题|描述|说明|检查|测试|ci)",
        r"(?:改(?:一下|[短长]一?点)吧?|(?:都|全)?(?:通过|过|绿)了吗)\s*$",
    ))
});

/// "现在还有哪些 PR 没合？", "#18、#19 检查都过了吗？": a question how things stand takes nothing back. The
/// first undid a click on "合并 #17" (real Claude, 12/26).
static HOW_IT_STANDS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^\s*(?:(?:那|现在|目前|还|我|有|剩)\s*)*(?:哪些|哪几个|几个|多少个?|什么)\s*(?:prs?|pull requests?)?\s*(?:是|还)?\s*",
        r"(?:(?:没|没有|未)\s*合(?:并|进去)?|开着|没关|等我看?|(?:可以|能)\s*合(?:并)?)(?:的|了|呢|吗)*\s*$|",
        r"^\s*(?:(?:[\w.-]+/[\w.-]+)?#\d+\s*(?:[、,，和与跟&]\s*)*)+的?\s*(?:现在)?\s*(?:ci|检查|测试)?\s*(?:现在)?(?:怎么样|如何|",
        r"(?:都|全)?(?:通过|过|绿|跑完|合|合并|好)了(?:吗|没有?))了?\s*$|",
        r"^\s*(?:which|what)\s+(?:prs?|pull requests?)\s+(?:is|are)\s+(?:still\s+|now\s+)*(?:open|left|unmerged|not merged(?: yet)?)\s*$|",
        r"^\s*(?:is|are)\s+(?:the checks of\s+)?#\d+(?:(?:\s*,|\s+and)\s*#\d+)*\s+(?:merged|green|in|done|passed)(?:\s+yet)?\s*$",
    ))
});

/// Whether all that the person typed is such questions, where their PRs are, or that somebody agreed.
pub(super) fn only_asks(words: &str) -> bool {
    if tells_where(words) || tells_of_a_yes(words) {
        return true;
    }
    let own = own_lines(words);
    let mut sentences = own
        .split(['。', '！', '!', '？', '?', '；', ';', '\n'])
        .filter(|s| !s.trim().is_empty())
        .peekable();
    sentences.peek().is_some() && sentences.all(|s| matches(&HOW_IT_STANDS, s))
}

/// "给我一张卡片，我一起点", "one card for both, please": how they want to be asked, not what about. The 一起 in
/// it undid two clicks on other PRs (real Claude, 12/26).
static ASK_ON_A_CARD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)[，,]\s*(?:请|麻烦|你)*(?:给我|发我|出|开|做|弄)\s*(?:一?张|个)\s*(?:卡片|卡)(?:就行|就好|吧)?",
        r"(?:\s*[，,]\s*(?:我|好|让我|方便我)*\s*(?:一起|一次|一并|统一)\s*(?:点|确认|批|回复?|答)(?:掉|完|了|就行|就好)*)?\s*(?:$|(?P<end>[。；;！!\n]))|",
        r",\s*(?:please\s+)?(?:(?:give|send|show) me\s+)?(?:one|a|a single) card(?: for (?:both|all|them|all of them))?(?:,?\s*please)?\s*(?:$|(?P<stop>[.;!\n]))",
    ))
});

/// "#58 也给我张卡片，一起点", "#54 和 #55 分两张卡片给我": no more than a wish for a card. The first undid the
/// clicks on two other PRs (real Claude, 12/26).
fn wants_a_card(sentence: &str) -> bool {
    static CARD: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)(?:给|发|出|开|做|弄|放).{0,8}(?:卡片|卡)|卡片.{0,4}给我|",
            r"\b(?:give|send|show|make) (?:me )?.{0,12}\bcards?\b|\bcards? for\b",
        ))
    });
    static THIS: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(r"(?i)它|[这那]个|跟|错|不对|\b(?:it|this|that|them|wrong|sorry|meant?)\b")
    });
    matches(&CARD, sentence) && !matches(&THIS, sentence)
}

/// "<link> ，另外两个也在这个仓库", the answer to Quoll's question where the PRs are. It undid the three
/// orders it was asked for (real Claude, 12/26).
fn tells_where(words: &str) -> bool {
    static WHERE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)^[\s，,、。]*(?:(?:https://[\w./-]+/pull/\d+|(?:[\w.-]+/[\w.-]+)?#\d+)[\s，,、。和跟与]*)*",
            r"(?:(?:另外|其[他它余]|剩下|[那这])?的?(?:[两俩二三四五六七八九十几]个?)?\s*(?:prs?)?\s*(?:也|都|全)*是?在\s*(?:[这那]|同一)?个?\s*(?:[\w.-]+/)?[\w.-]*\s*(?:仓库|repo)里?(?:的|面)?|",
            r"(?:(?:and )?(?:the )?(?:others?|rest|all|both|other two)(?: of them)? )?(?:is|are)?\s*(?:also |all |both )*in (?:the same|this|that) repo(?:sitory)?(?: too)?)[\s。.!！]*$",
        ))
    });
    matches(&WHERE, own_lines(words).trim())
}

/// The person's own lines without how they want to be asked, where that follows what about.
pub(super) fn without_card_wish(words: &str) -> String {
    let own = own_lines(words);
    all(&ASK_ON_A_CARD).map_or_else(
        || own.clone(),
        |re| re.replace_all(&own, "$end$stop").into_owned(),
    )
}

/// Whether `later`, said after the order to do `action` on the PR at `url`, takes that order back or
/// holds it up.
#[must_use]
pub fn undoes(later: &str, action: Action, url: &str) -> bool {
    // "#1 到 #3 等 Wim 看过再合" is of #2 as well.
    let later = &in_full(later, &BTreeSet::from([url.to_owned()]));
    is_other_number(later, url)
        || takes_back(later, action)
            && !only_asks(later)
            && !tells_of_a_yes_for(later, url)
            && !is_only_of_others(later, url)
}

/// Whether every sentence that the person typed names PRs, the one at `url` is none of them, and
/// each is an order to merge those or asks for something of theirs: "#3 绿了就合，#4 一样", sent as
/// "Merge #2" was clicked, undid that click (real Claude, 12/26). Nothing else will do: "打错了，是
/// #3" names only the other one too, and means that this one must not be merged.
pub(super) fn is_only_of_others(words: &str, url: &str) -> bool {
    let own = without_card_wish(words);
    let ours = url.rsplit('/').next().unwrap_or_default();
    let sentences: Vec<&str> = own
        .split(['。', '！', '!', '？', '?', '；', ';', '\n'])
        .flat_map(|s| s.split(". "))
        .filter(|s| !s.trim().is_empty())
        .collect();
    // The 后 of "检查通过后合" is no "later", and `once_passed` writes a 都 of its own.
    let as_order = |s: &str| match once_passed(s) {
        Some(order) if !s.contains("都合") => order.replacen("都合并", "合并", 1),
        Some(order) => order,
        None => s.to_owned(),
    };
    let is_order = |order: &str| {
        order
            .split(['。', '\n'])
            .filter(|o| !o.trim().is_empty())
            .all(|o| Action::Merge.asked_for(o) && is_plain(o, Action::Merge))
    };
    let holds_nothing = |s: &str| !matches(&NOT, &without(&PRAISE, s)) && !matches(&BEYOND, s);
    !sentences.is_empty()
        && sentences.iter().all(|s| {
            let named = numbers(s);
            let order = as_order(s);
            let known = || {
                is_same_too(s)
                    || wants_a_card(s) && holds_nothing(s)
                    || matches(&OF_IT, s) && holds_nothing(s)
                    || is_order(&order) && holds_nothing(&order)
            };
            !named.is_empty()
                && !named.contains(ours)
                && (holds_it(s) || they_wait(s) || known() || goes_on_about_them(s))
        })
}

/// Whether `sentence` says that the PRs it names wait for somebody, and at most how to be asked: "Carla 点头了
/// 才能进 #43、#44，卡片先拿来" undid the click on #41 (12/27).
fn they_wait(sentence: &str) -> bool {
    static CARD: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(
            r"^\s*(?:(?:你|请)*(?:先|现在)*(?:给我|发我|出)?\s*一?[张个]?卡片?(?:先|现在)*(?:给我|拿来|发来|出)?|我?(?:现在|先|马上|一起)*点(?:掉|了|完)?)\s*$",
        )
    });
    static MORE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(
            r"(?i)其[他它余]|剩|全|所有|每|一起合|它|这[两三几些]|错|\b(?:all|both|others?|rest|it|them|too)\b",
        )
    });
    let own = sentence.replace("一起点", "点");
    let (waits, rest): (Vec<&str>, Vec<&str>) =
        own.split(['，', ',']).partition(|c| waits_for_somebody(c));
    let of_several = numbers(sentence).len() > 1 || !sentence.contains('都');
    !waits.is_empty()
        && of_several
        && !matches(&MORE, &own)
        && waits.iter().all(|c| !numbers(c).is_empty())
        && rest.iter().all(|c| matches(&CARD, c))
}

/// Whether `sentence` begins with a PR and holds up that one: "#8 我还要补一行，先别合" and "#1 等 Selma
/// 点头再合", sent right after a click on other PRs, undid the click (real Claude, 12/26).
fn holds_it(sentence: &str) -> bool {
    static HOLDS: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)^\s*(?:[\w.-]+/[\w.-]+)?#\d+(?:.*[\s，,、])?(?:这个|那个|还|暂时|先|你|都不急)*",
            r"(?:(?:别|不要|不)(?:急着?)?合(?:并)?|放(?:着|一放)|等\s*[^，,]{1,20}(?:点头|同意|看过|看完|回复|确认|批准|通过)了?(?:以后|之后|后)?(?:再|才)(?:合(?:并)?|说))[了吧\s]*$|",
            // It cancelled the click on #65, whose conflict was being solved.
            r"^\s*(?:[\w.-]+/[\w.-]+)?#\d+\s*(?:的(?:合并)?冲突)?(?:这个|那个|你|也|就|先|暂时|还)*(?:别|不要|不用|不)(?:急着?|去)?(?:解决?|处理|动|碰)(?:合并)?(?:冲突)?[了吧\s]*$|",
            r"^\s*(?:please\s+)?(?:don['’]?t|do not) (?:solve|resolve|fix) (?:the )?(?:merge )?conflicts? (?:in|of|on) #\d+(?: yet)?\s*[.]?\s*$|",
            r"^\s*(?:please\s+)?(?:(?:don['’]?t|do not) merge|hold|leave)\s+#\d+(?:\s+(?:yet|open|for now))?\s*[.]?\s*$",
        ))
    });
    static MORE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(
            r"(?i)其[他它余]|剩|都|全|所有|每|一起|它|这[两三几些]|错|\b(?:all|both|others?|rest|it|them|too)\b",
        )
    });
    // "#3 合了吧，这个先放着": the one that is held is another than the one that is named.
    static MERGED: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(r"(?i)^\s*(?:[\w.-]+/[\w.-]+)?#\d+[^，,]*(?:合|并|收)[了掉吧]+[\s，,]")
    });
    matches(&HOLDS, sentence)
        && !matches(&MORE, sentence)
        && !matches(&MERGED, sentence)
        && numbers(sentence).len() == 1
}

/// Whether `sentence` begins with other PRs and says no more than that they are to be merged or need more work,
/// in whatever words: "#70 还要改" and "#65 跟 #66 我都看过了，合上吧" undid clicks on PRs they do not name, four
/// times in a day (real Claude, 12/26). The order itself is still judged by `refusal`; here it is enough that
/// nothing points back at the PR before, puts one before the other, or corrects.
fn goes_on_about_them(sentence: &str) -> bool {
    static THEM: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)^\s*(?:把\s*)?(?:(?:[\w.-]+/[\w.-]+)?#\d+[\s、,，和与跟及&]*)+",
            r"(?P<rest>[^#]*?\p{Han}[^#]*)$",
        ))
    });
    static MERGED: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(r"(?i)合|并|收(?:了|进|掉|下)|进\s*(?:main|master|trunk|主干|主分支)")
    });
    static MORE_WORK: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(
            r"^(?:这个|那个|我)*(?:还|再)?(?:要|得|需要|在)(?:再|继续)?(?:改|修|补|写|调)(?:完|好)?(?:一?(?:[下点段行处些]|会儿?))?[吧了呢]?$",
        )
    });
    static BACK: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)[它他她这那]|前面|刚才|上面|之前|原来|主意|换|错|是|才|对|只|就[行好够]|够了|更|优先|急|适|[其剩]|别的|另|全|所有|每|",
            r"而|代|依赖|基于|[先再后]|成\s*[一同]|[到入]\s*$|",
            r"\b(?:this|that|it|first|instead|only|rest|others?|all|both)\b",
        ))
    });
    let named = numbers(sentence).len();
    let captures = all(&THEM).and_then(|re| re.captures(sentence));
    let Some(rest) = captures.as_ref().and_then(|c| c.name("rest")) else {
        return false;
    };
    let rest = rest.as_str().trim();
    if matches(&MORE_WORK, rest) {
        return true;
    }
    // 都 and 一起 are about the PRs named where these are several.
    let of_several = named > 1
        || !["都", "一起", "一块", "一并"]
            .iter()
            .any(|w| rest.contains(w));
    matches(&MERGED, rest)
        && of_several
        && !matches(&BACK, rest)
        && !matches(&NOT, &without(&PRAISE, rest))
        && rest.split(['，', ',']).all(says_no_more)
}

/// Whether `part`, said of PRs that are to be merged, is known to say nothing else. "手滑", "弄反了", "main 冻结了"
/// and "我来合" took nothing back (exploratory TQ138, 12/27), and such words have no end.
fn says_no_more(part: &str) -> bool {
    static ORDER: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(concat!(
            r"(?i)合(?:并|上|掉|进去?|进来)?|并(?:进去?|掉)|收(?:进去?|掉|下)?|(?:放|推)?进\s*(?:main|master|trunk|主干|主分支)|",
            r"我?(?:都|也|全)?(?:看|检查|试|测)(?:过|完|好)?了|没(?:什么)?问题|检查|测试|\bci\b|(?:通|都)?过了|变?绿了|",
            r"都|也|一起|一块儿?|一并|可以|能|直接|现在|一下|帮我|麻烦|给我|把|啦|了|吧|呢|哈|请|你|我看|完?告诉我(?:一声)?|[\s、。！!~～]",
        ))
    });
    static ASIDE: LazyLock<Option<Regex>> =
        LazyLock::new(|| regex(r"谢|辛苦|冲突|撞|理顺|解决|处理|没问题|挺好|不错"));
    part.trim().is_empty() || matches(&ASIDE, part) || without(&ORDER, part).trim().is_empty()
}

/// "#3!", sent alone after an order for the PR at `url`: the number was wrong.
pub(super) fn is_other_number(words: &str, url: &str) -> bool {
    static NUMBER_ONLY: LazyLock<Option<Regex>> =
        LazyLock::new(|| regex(r"^[\s*]*(?:[\w.-]+/[\w.-]+)?#\d+[\s*!！。.]*$"));
    let own = own_lines(words);
    let ours = url.rsplit('/').next().unwrap_or_default();
    matches(&NUMBER_ONLY, &own) && !numbers(&own).contains(ours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_alone_corrects_the_one_before() {
        let url = "https://github.com/acme/app/pull/2";
        for (words, other) in [("#3", true), ("*#3", true), ("#3！", true), ("#2", false)] {
            assert_eq!(is_other_number(words, url), other, "{words}");
        }
        assert!(!is_other_number("合并 #3", url));
    }

    #[test]
    fn others_that_wait_for_somebody_take_nothing_back() {
        let url = "https://github.com/acme/app/pull/41";
        for words in [
            "Carla 点头了才能进 #43、#44，卡片先拿来",
            "#43 和 #44 等 Wim 看过再合，先给我卡片，我现在点掉",
            "#43、#44 都要等 Carla 点头才能合",
            "Wim 说可以，不过 #42 里打扫那句要先改",
        ] {
            assert!(!undoes(words, Action::Merge, url), "{words}");
        }
        for words in [
            "Carla 点头了才能进 #41、#44，卡片先拿来",
            "#40 到 #44 等 Wim 看过再合",
            "Wim 说可以，不过 #42 要先进",
            "#43 等 Carla 点头才能合，先都放着",
            "Carla 点头了才能进 #43，其他的也一样",
            "等 Carla 点头再合",
            "Carla 点头了才能合，#43 也是",
            "Wim 说可以，不过 #41 里打扫那句要先改",
            "Wim 说可以，不过先别合",
        ] {
            assert!(undoes(words, Action::Merge, url), "{words}");
        }
    }

    #[test]
    fn a_question_takes_nothing_back() {
        let url = "https://github.com/acme/app/pull/17";
        for words in [
            "现在还有哪些 PR 没合？",
            "还有哪些没合？",
            "https://github.com/acme/app/pull/18 ，另外两个也在这个仓库",
            "https://github.com/acme/app/pull/17，都在这个仓库",
            "都在 acme/app 仓库里",
            "the others are in the same repo",
            "还有几个 PR 开着？",
            "哪些可以合？",
            "#18、#19、#20 检查都过了吗？",
            "#17 合了吗？",
            "#17 现在怎么样了？",
            "Which PRs are still open?",
            "Are #17 and #18 merged yet?",
        ] {
            assert!(!undoes(words, Action::Merge, url), "{words}");
        }
        for words in [
            "还有哪些没合？先别合",
            "还有哪些 PR 没看？都先放着",
            "为什么 #17 要合？",
            "#17 检查过了吗，没过就别合",
            "哪些不该合？",
            "https://github.com/acme/app/pull/18，先别合",
            "https://github.com/acme/app/pull/18 ，另外两个不在这个仓库",
            "https://github.com/acme/app/pull/18 才对",
            "What is #17 for?",
        ] {
            assert!(undoes(words, Action::Merge, url), "{words}");
        }
    }

    #[test]
    fn words_about_other_prs_only() {
        let of_others =
            |words: &str| is_only_of_others(words, "https://github.com/acme/app/pull/2");
        for words in [
            "#3 绿了就合，#4 一样",
            "#3 没问题，合吧",
            "合并 https://github.com/acme/app/pull/3",
            "#3 的标题改短一点。#4 检查过了吗？",
            "merge #3",
            "#3 我还要补一行，先别合",
            "#3 等 Selma 点头再合",
            "#3 先放着。#4 没问题，合吧",
            "don't merge #3 yet",
            "#9 和 #10 检查通过后合，给我一张卡片，我一起点",
            "#3 和 #4 绿了就合，给我张卡片",
            "merge #3 and #4, one card for both please",
            "#38 也一样",
            "#38 先别解决冲突",
            "#38 的冲突你先别处理",
            "don't resolve the conflicts in #3 yet",
            "#58 也给我张卡片，一起点",
            "#54 和 #55 分两张卡片给我",
            "give me a card for #3",
            "#70 还要改",
            "#70 我还要补一段",
            "#70 还要改，先别合",
            "#55、#56、#57 都收了吧，撞上的地方你来理顺",
            "#65 跟 #66 我都看过了，合上吧",
            "#62 #63 #64 一块儿进 main 吧",
            "把 #67 和 #68 一起并进去，辛苦",
        ] {
            assert!(of_others(words), "{words}");
        }
        for words in [
            "",
            "等一下",
            "#2 和 #3 一起合",
            "先合 #3",
            "#3 合了，其他的放着",
            "#3 合了再说",
            "只合 #3，别的不动",
            "#3 绿了就合。这个改一下标题",
            "merge #3 first",
            "merge #3 and leave the rest",
            "只合 #3",
            "改成合 #3",
            // The wrong number, or what this one has to do with the other.
            "打错了，是 #3",
            "#3 先别合，都等一下",
            "#3 合了再合",
            "#3 先别合。这个也是",
            "先别合，#3 有问题",
            "#3 有冲突，先别合它们",
            "#3 和 #4 等 Selma 点头再合，其他的也是",
            "是 #3",
            "#3!",
            "我说的是 #3",
            "搞错了，合 #3",
            "换 #3 吧",
            "sorry, I meant #3",
            "oops, wrong one, merge #3",
            "这个依赖 #3",
            "#3 替代了它",
            "合到 #3 里",
            "跟 #3 一起合",
            "it breaks #3",
            "给我一张卡片，我一起点",
            "#3 给我张卡片，其他的先放着",
            "#3 先给我张卡片",
            "#3 先别解决冲突，都先放着",
            "#3 和它先别解决冲突",
            "打错了，是 #3，给我张卡片",
            "#3 给我张卡片，跟它一起点",
            "合并 #3，给我一张卡片，跟它一起点",
            "#3 检查通过后都合",
            "#3 和 #4 检查通过后再合，其他的也是",
            "合并 #3，给我一张卡片，先别合",
            "合并 #2 和 #3，给我一张卡片，我一起点",
            "#3 还要改，都等一下",
            "#3 要改的地方它也有",
            "#3 都收了吧",
            "#3 一起收了吧",
            "#3 收了就行",
            "#3 和 #4 都合了，其他的不动",
            "#3 和 #4 先合",
            "#3 和 #4 合了再说",
            "#3 才要合",
            "#3 更该合",
            "#3 和 #4 跟这个一起进 main",
            "#3 和 #4 合成一个",
            "等 #3 收了吧",
            "#3 合了吧，这个先放着",
            "#3 收了吧，我改主意了",
            "#3 合了吧，弄反了",
            "#3 和 #4 合并，手滑",
            "#3 和 #4 合并，main 冻结了",
            "#3 和 #4 我来合",
            "#3 和 #4 合并完问我一声",
            "#3 和 #4 都别进 main",
        ] {
            assert!(!of_others(words), "{words}");
        }
    }

    #[test]
    fn a_default_branch_that_is_not_main() {
        let of_others =
            |words: &str| is_only_of_others(words, "https://github.com/acme/app/pull/2");
        assert!(of_others("#62 #63 #64 一块儿进 trunk 吧"));
        assert!(!of_others("#3 和 #4 合并，trunk 冻结了"));
        assert!(!of_others("#3 和 #4 都别进 trunk"));
    }
}

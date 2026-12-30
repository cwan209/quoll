//! "珠子店的 96 合，90 先别合": one sentence orders a PR and holds up another, by numbers without a `#`. The hold was
//! taken for one of everything, and what was ordered cost a card (three times); "珠子店的 94 等我看过再合", said after a
//! click on two PRs of the other repository, undid that click (real Claude, 12/29).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::{all, matches, own_lines, regex};

const ENDS: [char; 14] = [
    '，', ',', '。', '；', ';', '！', '!', '？', '?', '\n', '（', '）', '(', ')',
];

/// A clause that holds up PRs by their numbers, and says nothing else. Not "90 也先别合": what else is held stands
/// somewhere else.
static HELD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let one = r"(?:[^\s\d\p{P}它他她这那跟和与连]{1,8}的\s*)?";
    let listed = r"(\d{1,7}(?:(?:\s*[、和跟与]\s*|\s+)\d{1,7})*)";
    regex(&format!(
        concat!(
            r"(?i)^(?:嗯|好的?|但是?|不过)?\s*(?:",
            r"(?:先\s*)?(?:别|不要|不能)\s*(?:急着)?\s*(?:让|把|动|碰|合并?|并)?\s*{one}{listed}\s*(?:进去?|合并?|并|动|上)?|",
            r"{one}{listed}\s*(?:都)?\s*(?:先\s*)?(?:别|不要|不能)\s*(?:急着)?\s*(?:进去?|合并?|并|动|碰|上)?|",
            r"{one}{listed}\s*(?:都)?\s*(?:先|得|要)?\s*等\s*[^\d它这那]{{1,16}}?(?:再|才)\s*(?:能|可以)?\s*(?:进去?|合并?|并|动|上|说)|",
            r"(?:please\s+)?(?:don['’]?t|do not)\s+merge\s+(\d{{1,7}}(?:\s+and\s+\d{{1,7}})*)(?:\s+yet)?",
            r")\s*(?:了|吧|啊|哦)?\.?$",
        ),
        one = one,
        listed = listed
    ))
});
/// "42 先别合，41 也是": what is said of one is said of the next.
static ALIKE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(r"(?i)也|还有|一样|同[样理上]|\b(?:too|also|same|either|neither|likewise|and)\b")
});
/// The second half of it, and nothing else: "珠子店的 152 先别合，155 也是" undid a click on #201 of two minutes
/// before, three cards (real Claude, 12/30).
static SO_IS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^(?:还有\s*)?(?:[^\s\d\p{P}它他她这那跟和与连]{1,8}的\s*)?(\d{1,7}(?:(?:\s*[、和跟与]\s*|\s+)\d{1,7})*)\s*",
        r"(?:(?:也|都|一样|同样|同理)(?:是|一样|同样|同理|都|先|别|不要|不能|等等|放着|合并?|动)*|(?:is )?(?:too|as well|neither|either|the same))\s*(?:了|吧|啊|哦)?\.?$",
    ))
});
/// "珠子店的 112 你有什么要我定的，先问我，别等": what follows is of #112. It kept Quoll from the solved conflict of
/// #108 (real Claude, 12/29).
static MAY_ASK: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?:有什么|有没有|有啥|还有什么).{0,6}(?:定|问|决定|拿主意|确认)(?:的|吗)?$|",
        // "你先问我一句" about #179 made the yes to #183 of half a minute before forgotten, two of two.
        r"(?:检查|测试|ci).{0,4}(?:过了?|绿了?|完了?|好了?)(?:之?后)?怎么办$|(?:检查|测试|ci)过没过(?:都|也)?不用管$",
    ))
});
static ASKS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"^(?:你|就|都|先|直接|现在就|马上|尽管|在这儿|在这里|在聊天里)*\s*问我(?:一句|一下|一声|就行|吧)*$|",
        r"^(?:别|不要|不用)(?:等(?:了|着)?|(?:放|出|开|发|给我)?(?:一?张)?卡片?)$|^问完[^合进并推放]*$",
    ))
});
static GOES: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)合|进|并|放|送|\b(?:merge|ship|land)\b"));
static STAYS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)不|别|没|等|先|停|慢|缓|留|搁|再|\b(?:not|don['’]?t|wait|hold|keep|leave|later|yet)\b|n['’]t\b",
    )
});

/// "42 先别合，其余的我晚上看": the rest waits too. It let what was to be merged once green go (exploratory TQ171,
/// 12/30).
static REST: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let some = r"(?:的|[一两三四五六七八九几\d]+\s*个)";
    regex(&format!(
        concat!(
            r"(?i)(?:(?:剩下?|剩余|余下|其余)(?:那?{some})?|(?:其[他它]|另外|别){some}|另一个|其[他它]\s*(?:prs?|都))(?:都|全|那?些|prs?|\s)*",
            r"(?:$|[我等先再明后今晚下周星回过改想不别放留搁待慢缓])|",
            r"\b(?:rest|others?)\b.*\b(?:waits?|holds?|later|tonight|tomorrow|until|not|too|myself)\b|",
            r"\b(?:wait|hold|leave|keep|nor)\b.*\b(?:rest|others?)\b",
        ),
        some = some
    ))
});
static REST_GOES: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)看过了|没意见|没问题|可以|照旧|照常|不用|不必|不变|不管|不受?影响|放心|检查|测试|绿|过了?就|no need|n['’]t (?:need|have)|\bok\b|行(?:了|$)",
    )
});
static REST_LATER: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)明|后天|晚|下[午个]|周|星期|回头|过|改天|再|等|不|别|没|着"));

fn rest_waits(clause: &str) -> bool {
    matches(&REST, clause)
        && !matches(&REST_GOES, clause)
        && (!matches(&GOES, clause) || matches(&REST_LATER, clause))
}

/// What the person typed in `text`, without the clauses that hold up only PRs of `known` other than the one at
/// `url`. All of it when any other clause may put this one beside them.
#[must_use]
pub fn without_others(text: &str, url: &str, known: &BTreeSet<String>) -> String {
    let own = own_lines(text);
    let ours = url.rsplit('/').next().unwrap_or_default();
    let is_open = |n: &str| known.iter().any(|u| u.rsplit('/').next() == Some(n));
    let numbers = |t: &str| -> Vec<String> {
        let words = t.split(|c: char| !c.is_ascii_digit());
        words.filter(|n| !n.is_empty()).map(str::to_owned).collect()
    };
    let of_others = |part: &str, says: &LazyLock<Option<Regex>>| {
        let hit = all(says).and_then(|r| r.captures(part));
        let listed = hit.and_then(|c| c.iter().skip(1).flatten().next().map(|m| m.as_str()));
        listed.is_some_and(|l| numbers(l).iter().all(|n| n != ours && is_open(n)))
    };
    let parts: Vec<&str> = own.split_inclusive(ENDS).collect();
    let bare = |p: &str| p.trim_end_matches(ENDS).trim().to_owned();
    // "41, 42 先别合" is of both.
    let goes_on = |i: usize| {
        let leads = parts
            .get(i)
            .is_some_and(|p| p.trim_start().starts_with(|c: char| c.is_ascii_digit()));
        let before = i.checked_sub(1).and_then(|b| parts.get(b));
        leads && before.is_some_and(|b| bare(b).ends_with(|c: char| c.is_ascii_digit()))
    };
    let (mut asks, mut before) = (false, false);
    let held: Vec<bool> = (parts.iter().enumerate())
        .map(|(i, p)| {
            let p = bare(p);
            let named = numbers(&p);
            let of_it = !named.is_empty() && named.iter().all(|n| n != ours && is_open(n));
            let follows = asks && matches(&ASKS, &p);
            asks = follows || of_it && matches(&MAY_ASK, &p);
            let as_before = before && of_others(&p, &SO_IS);
            before = asks || (as_before || of_others(&p, &HELD)) && !goes_on(i);
            before
        })
        .collect();
    let beside = parts.iter().zip(&held).filter(|(_, h)| !**h).any(|(p, _)| {
        let p = bare(p);
        let named = numbers(&p).iter().any(|n| n == ours);
        let stays = matches(&STAYS, &p);
        named && stays || matches(&ALIKE, &p) && (stays || !matches(&GOES, &p))
    });
    if !held.contains(&true) {
        return own;
    }
    let left = parts.iter().zip(&held).filter(|(_, h)| !**h);
    let left: String = left.map(|(p, _)| *p).collect();
    // The one at `url` is of the rest, unless it is named.
    if !numbers(&own).iter().any(|n| n == ours) && left.split(ENDS).any(rest_waits) {
        return format!("先别合。{left}");
    }
    if beside { own } else { left }
}

#[cfg(test)]
mod tests {
    use super::super::Action;
    use super::super::{holds_up, is_plain_hold, sets_a_wait, undoes, undoes_green};
    use super::*;

    const PR: &str = "https://github.com/acme/site/pull/41";

    fn left(text: &str) -> String {
        let of = |n: &str| PR.replace("41", n);
        without_others(text, PR, &["40", "41", "42", "43"].map(of).into())
    }

    #[test]
    fn a_hold_of_another_number_is_not_for_this_one() {
        for t in [
            "珠子店的 41 合，42 先别合",
            "夜校的 40 我看过了，合。珠子店的 41 也合，42 先别合",
            "42 先别合，41 合了吧",
            "41 合。42 和 43 先别动",
            "41 合，先别让 42 进，我还没看",
            "#41 合，42 先别合",
            "merge 41, don't merge 42 yet",
            "珠子店的 42 等我看过再合",
            "珠子店的 42 先别合，43 也是",
            "42 先别合，40 和 43 也一样",
            "42 先别合，43 也先别合",
            "don't merge 42 yet, 43 too",
            "42 等 Rosa 看过再合",
            "42 43 都先别合",
            "珠子店的 42 你有什么要我定的，先问我，别等。问完接着帮我数一下两个仓库的 src 里各有几个文件",
            "夜校的 42 检查过了怎么办，你先问我一句，不要放卡片",
            "夜校的 40 检查过没过不用管。珠子店的 42 检查过了怎么办，你先在这儿问我一句，不要放卡片。问完接着帮我数一下夜校的 docs 里有几篇",
        ] {
            let l = left(t);
            assert!(!is_plain_hold(&l, PR), "{t}: {l}");
            assert!(!sets_a_wait(&l, PR), "{t}: {l}");
            assert!(!holds_up(&l), "{t}: {l}");
            assert!(
                !undoes(&l, Action::Merge, PR) || l.contains("41"),
                "{t}: {l}"
            );
            assert!(!undoes_green(&l, PR, true), "{t}: {l}");
        }
    }

    #[test]
    fn what_may_be_of_this_one_too_stays() {
        for t in [
            "先别合",
            "42 有什么要我定的，先问我，先别合",
            "41 先别合",
            "41, 42 先别合",
            "41、42 先别合",
            "42 先别合，41 也是",
            "42 先别合，41 一样",
            "42 先别合，43 也是，41 也是",
            "42 先别合，44 也是",
            "42 先别合，43 也是，都别合",
            "42 先别合，41 也先等等",
            "42 先别合，另一个也别动",
            "41 先放着，42 先别合",
            "42 先别合，都先别合",
            "它跟下面的 42 先别合",
            "先放着，42 也先别合",
            "44 先别合",
            "42 号先别合",
            "42 个订单先别合",
            "先别合，42 的人还没问",
            "don't merge 42, 41 too",
        ] {
            assert!(is_plain_hold(&left(t), PR), "{t}: {}", left(t));
        }
        for t in [
            "41 等我看过再合",
            "你有什么要我定的，先问我",
            "41 有什么要我定的，先问我",
        ] {
            assert_eq!(left(t), t);
        }
        assert_eq!(
            left("42 等 Rosa 看过再合，41 也是"),
            "42 等 Rosa 看过再合，41 也是"
        );
        assert_eq!(left("42 等 41 合了再合"), "42 等 41 合了再合");
    }

    #[test]
    fn the_rest_waits_too() {
        for t in [
            "42 先别合，剩下的等我",
            "42 等我看过再合，剩下两个明天",
            "42 先别合，其余的我晚上看",
            "42 先别合，剩下的明天再合",
            "42 先别合。其他的先放着",
            "42 先别合，另外两个我再看看",
            "don't merge 42, nor the others",
            "don't merge 42, the rest can wait",
            "42 先别合，剩下那个我想想",
            "42 先别合，剩余的明天看",
            "42 先别合，其他 PR 我周末看",
            "42 先别合，剩下的周一说",
            "42 先别合，另一个我还没看",
            "don't merge 42, I'll look at the others tonight",
        ] {
            let l = left(t);
            assert!(
                is_plain_hold(&l, PR) && undoes_green(&l, PR, false),
                "{t}: {l}"
            );
        }
        for t in [
            "42 先别合，剩下的合了吧",
            "42 先别合，剩下的先合",
            "42 先别合，别的都可以",
            "42 先别合，剩下的我看过了，没问题",
            "42 先别合，其他的不用等",
            "42 先别合，其他页面我晚上看",
            "42 先别合，另外我想改一下标题",
            "42 先别合，41 合了吧，剩下的我晚上看",
            "42 先别合，其他的照旧",
            "don't merge 42, merge the rest",
            "don't merge 42, no need to wait for the rest",
            "42 先别合，剩下的过了就合",
            "42 先别合，其余的等检查过了就合",
            "42 先别合，其他两个不受影响",
            "42 先别合，剩下的不用再问我",
        ] {
            let l = left(t);
            assert!(!is_plain_hold(&l, PR), "{t}: {l}");
        }
    }
}

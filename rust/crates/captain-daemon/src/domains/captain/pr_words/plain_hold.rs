//! "先别合" said outright. A model that reads what the patterns do not know may not get past it
//! (Luke 12/27 let one read them; `service/pr_second_look.rs`).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::held::LISTED;
use super::ranges::in_full;
use super::several::{found, prs_by_number};
use super::{BARE, own_lines, regex, replaced, urls, without};

static HOLD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)(?:别|不要|不许|不能|不准|不用|不|勿|暂停|取消|停止)\s*(?:再|急着|自动|直接)?\s*(?:把[^，,。；;！!？?\n]{0,12})?(?:合|并|收|merge)|先不要|先别|",
        r"\b(?:don['’]?t|do not|not|never|no|stop|cancel|hold off(?: on)?|without)\s+(?:\w+\s+)?merg\w+|\b(?:hold off|not yet)\b",
    ))
});
/// "合不合？" asks, "不合适" and "别的合了" say nothing of holding it up.
static OTHER: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"合不合并?|并不|不[合并](?:适|理|格|规|排)|(?:分|特|个|区|差|级|类)别|别的|不(?:得不|能不|要紧)",
    )
});
/// "合并，别再问我": what must not happen there is the asking.
static ASKING: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)(?:先?别|不要|不用|无需)\s*(?:再|又)?\s*(?:来|回头)?\s*(?:问|确认|弹|发|给我|等我)|\b(?:don['’]?t|do not|no need to) (?:ask|confirm)",
    )
});
/// "刚才先别合的 358 359 也可以合了" says which ones were held up, and lets them go. In "371 合了吧，刚才先别合的 …" it
/// was a hold of 371 (real Claude, 12/30). Not "先别合的都放着" (exploratory TQ182, 12/30).
static LET_GO: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)(?:先\s*)?(?:别|不要|不能|不让|不)\s*(?:再|急着)?\s*(?:合并?|并|进|动|上)\s*的",
        r"[\d\s#、和跟与到号那这几两三四五六七八九十些个]*(?:pr\s*)?(?:现在|这下)?\s*(?:(?:也|都|就|全|可以|能)\s*)+(?:合并?|并|进|送|放[行过])[了吧啦呗掉去走上]*\s*$",
    ))
});
/// "先别合的都放着" names nobody: the ones held up stay so, and what was ordered goes on.
static HELD_BEFORE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?:先\s*)?(?:别|不要|不能|不让|不)\s*(?:再|急着)?\s*(?:合并?|并|进|动|上)\s*的(?:都|也|几|那|这|我)",
    )
});
const ENDS: [char; 14] = [
    '，', ',', '。', '；', ';', '！', '!', '？', '?', '\n', '（', '）', '(', ')',
];

/// Whether `text` holds up the merge of the PR at `url` in so many words: it names it beside the
/// "don't", or no PR at all.
#[must_use]
pub fn is_plain_hold(text: &str, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    let known = BTreeSet::from([url.to_owned()]);
    let own = in_full(&own_lines(text), &known);
    let mut named: BTreeSet<String> = BTreeSet::new();
    own.split(ENDS).any(|part| {
        let mut here = prs_by_number(part);
        here.extend(
            urls(part)
                .iter()
                .filter_map(|u| Some(u.rsplit('/').next()?.to_owned())),
        );
        if !here.is_empty() {
            named = here;
        }
        let mut own = without(&LET_GO, part);
        if !own.contains(|c: char| c.is_ascii_digit()) {
            own = without(&HELD_BEFORE, &own);
        }
        let plain = replaced(&ASKING, &without(&OTHER, &own), " ");
        super::matches(&HOLD, &plain) && (named.is_empty() || named.contains(number))
    })
}

/// Whether `text` names the PR at `url` by its number, alone, in a list or in a range.
#[must_use]
pub fn names(text: &str, url: &str, known: &BTreeSet<String>) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    // "31 到 34" has no `#`, and "56 起到 58" is one as well (real Claude, 12/27).
    let sharp = replaced(&TWO, text, "#$1 到 #$2");
    urls(text).contains(url) || prs_by_number(&in_full(&sharp, known)).contains(number)
}

/// Whether `text` speaks of the PR at `url` by its number without a `#`: "22 可以，合吧". Not "22 个订单" or "21:22".
#[must_use]
pub fn says_number(text: &str, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    let alone = Regex::new(&format!(
        r"(?:^|[^0-9A-Za-z.:：/$¥_-]){number}\s*(?:$|\.(?:\D|$)|[^\s0-9A-Za-z.:：/%_个份条点分岁元块天页行次单月日年秒-])"
    ));
    let own = own_lines(text);
    alone.is_ok_and(|r| own.lines().any(|l| r.is_match(l.trim())))
}

/// "珠子店 366 367 夜校 396 都合了吧": where the next numbers are, between two of them. Not what becomes of the ones
/// before: "41 关掉 42 43 都合了吧" ordered #41 as well (exploratory TQ183, 12/30).
static NEXT_PLACE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(\b\d{2,7})[\s，,、]+(?:还有|以及|和|跟|与)?\s*[\p{Han}&&[^合并进动等先别不没未要改看问可能行好过完了后前再也就都只是到成分秒天年月个张条件位关留弃废撤丑错给归缓除外冲突修重明早晚挂跳红坏差慢停删扔退拒换补缺乱暂还继续算让待过期罢搁略滚打驳消推迟甭疑怪失败掉我他她你谁]]{2,6}的?\s*(#?\d{2,7}\b)",
    )
});

/// `line` without such places, when it ends with one word for all of its numbers.
fn without_places(line: &str) -> String {
    static ALL: LazyLock<Option<Regex>> = LazyLock::new(|| {
        // Who has PRs of two places in mind names the first one as well.
        regex(
            r"^\W*(?:好的?|嗯|那)?[\s，,]*\p{Han}{2,6}\s*#?\d.*\d\s*(?:这[\p{Han}\d]{1,2}个)?\s*(?:也|就)?都(?:可以|能)?(?:合|进|并)[^\d]{0,4}$",
        )
    });
    if super::matches(&ALL, line) {
        replaced(&NEXT_PLACE, line, "$1 $2")
    } else {
        line.to_owned()
    }
}

/// Whether `text` lets the PR at `url` go by its number without a `#`: "发货的人说 22 可以", "合 22 吧". Only words
/// known to follow a PR count: "3 件事都好了，合吧" lifted the hold of "先别让 3 进" (exploratory TQ167, 12/29).
#[must_use]
pub fn lets_number_go(text: &str, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    // "63 64 68 都合了吧" has only spaces between them (real Claude, 12/29).
    let and = r"(?:\s*(?:[、,，和跟与]|and)\s*|\s+)";
    let listed = format!(r"(?:\d{{1,7}}{and})*{number}(?:{and}\d{{1,7}})*\s*");
    let known = Regex::new(&format!(
        concat!(
            r"(?i)(?:^|[^0-9a-z.:：/$¥_第约到成是于天周期本分剩数月\s-]\s*|\b(?:says?|said|and|then|so|ok|yes)\s+){listed}",
            r"(?:可以|能|行(?:$|[^a-z\p{{Han}}]|了|吧|的)|也|都(?:可以|行|进|合|好|过|没问题|ok)|没(?:事|啥|什么|问题)|通过|批|已经|不等|这个|那个|过|进|合(?:[^\s\d]|$)|并|好|走|送|放|ok|now\\b|(?:is|are|can|looks?|may)\b)|",
            r"(?:^|[，,。；;！!？?、]\s*|(?:合并?|并|放|送|让|那就)了?\s*|\b(?:merge|land|ship)\s+){listed}(?:$|[，,。；;！!？?.]|吧|了|now\b)",
        ),
        listed = listed
    ));
    let own = own_lines(text);
    known.is_ok_and(|r| (own.lines()).any(|l| r.is_match(&without_places(l.trim()))))
}

/// Whether `text` names the PR at `url`, with a `#` or without.
#[must_use]
pub fn speaks_of(text: &str, url: &str, known: &BTreeSet<String>) -> bool {
    names(text, url, known) || says_number(text, url)
}

/// A clause that holds up PRs by their numbers without a `#`, and says nothing else. Not "29 号先别合": that
/// may be a day.
static OF_NUMBERS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^(?:那|嗯|好|但|不过|还有)?\s*(?:",
        r"(?:先\s*)?(?:别|不要|不能)\s*(?:急着)?\s*(?:让|把|动|碰|合并?|并)?\s*(?:[\p{Han}&&[^除了外不只就别等先再也都让把前后其余剩共这那些第到过年月日号点分]]{2,6}的?\s*)?(\d{1,7}(?:\s*[、和跟与]\s*\d{1,7})*)\s*(?:进去?|合并?|并|动|上)?|",
        r"(?:[\p{Han}&&[^除了外不只就别等先再也都让把前后其余剩共这那些第到过年月日号点分]]{2,6}的?\s*)?(\d{1,7}(?:\s*[、和跟与]\s*\d{1,7})*)\s*(?:都|也|还)?\s*(?:先\s*)?(?:别|不要|不能)\s*(?:急着)?\s*(?:进去?|合并?|并|动|碰|上)?|",
        r"(?:please\s+)?(?:don['’]?t|do not)\s+merge\s+(\d{1,7}(?:\s+and\s+\d{1,7})*)(?:\s+yet)?",
        r")\s*(?:了|吧|啊|哦)?\.?$",
    ))
});

/// Whether every hold in `text` is of other PRs in `known`, by numbers without a `#`: "先别让 29 进，发货的人还没问"
/// held up each PR ordered before it (real Claude, 12/29).
#[must_use]
pub fn holds_only_others(text: &str, url: &str, known: &BTreeSet<String>) -> bool {
    let is_open = |n: &str| known.iter().any(|u| u.rsplit('/').next() == Some(n));
    !speaks_of(text, url, known) && holds_only(text, url, &is_open)
}

/// Whether every hold in `text` is of a number that is not the one of the PR at `url`, open or not. "401 先别合" was
/// no word about #400, whose failed checks nobody told then; it may be a slip of the pen, so it is in doubt
/// (real Claude, 12/30). Nor was "482 483 合了吧，夜校 512 先别合", which orders this one in the same breath: said twice,
/// and then a card (real Claude, 12/30).
#[must_use]
pub fn holds_another_number(text: &str, url: &str) -> bool {
    let known = BTreeSet::from([url.to_owned()]);
    let number = url.rsplit('/').next().unwrap_or_default();
    let has_it = |part: &&str| {
        part.split(|c: char| !c.is_ascii_digit())
            .any(|n| n == number)
    };
    let own = own_lines(text);
    let mut of_it = own.split(ENDS).filter(has_it).peekable();
    // "41，401 先别合" is one list, and "401 先别合，41 也是" is of both.
    let is_order = |part: &str| {
        !part.trim_end().ends_with(|c: char| c.is_ascii_digit())
            && ["合", "并", "进", "可以", "merge"]
                .iter()
                .any(|w| part.contains(w))
            && lets_number_go(part, url)
    };
    let ordered = of_it.peek().is_some() && of_it.all(is_order);
    (ordered || !speaks_of(text, url, &known)) && holds_only(text, url, &|n| n != number)
}

/// Whether `text` has a number that is the one of the PR at `url` but for one slip: "499 先别合" may well mean #419,
/// and so may "49", "4119" and "491" (exploratory TQ185, 12/30), unless #419 is named beside it.
#[must_use]
pub fn may_mean_it(text: &str, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    let without = |n: &str, at: usize| format!("{}{}", &n[..at], &n[at + 1..]);
    let one_more = |long: &str, short: &str| {
        long.len() == short.len() + 1
            && short.len() > 1
            && (0..long.len()).any(|at| without(long, at) == short)
    };
    let is_close = |n: &str| {
        let differ: Vec<usize> = (n.bytes().zip(number.bytes()).enumerate())
            .filter_map(|(at, (a, b))| (a != b).then_some(at))
            .collect();
        let swapped = |at: usize, next: usize| {
            let (n, number) = (n.as_bytes(), number.as_bytes());
            next == at + 1 && n[at] == number[next] && n[next] == number[at]
        };
        let as_long = n.len() == number.len()
            && match differ[..] {
                [_] => true,
                [at, next] => swapped(at, next),
                _ => false,
            };
        as_long || one_more(n, number) || one_more(number, n)
    };
    let numbers = || text.split(|c: char| !c.is_ascii_digit());
    numbers().any(is_close) && !numbers().any(|n| n == number)
}

/// Whether each hold in `text` is of numbers without a `#` that `may_be` takes for a PR.
fn holds_only(text: &str, url: &str, may_be: &dyn Fn(&str) -> bool) -> bool {
    let own = own_lines(text);
    if !prs_by_number(&own).is_empty() || !urls(&own).is_empty() {
        return false;
    }
    let of_others = |part: &str| {
        let hit = OF_NUMBERS.as_ref().and_then(|r| r.captures(part.trim()));
        let listed = hit.and_then(|c| c.iter().skip(1).flatten().next().map(|m| m.as_str()));
        listed.is_some_and(|l| {
            let mut all = l
                .split(|c: char| !c.is_ascii_digit())
                .filter(|n| !n.is_empty());
            all.all(may_be)
        })
    };
    let mut holds = (own.split(ENDS))
        .filter(|part| is_plain_hold(part, url))
        .peekable();
    holds.peek().is_some() && holds.all(of_others)
}

/// Whether `text` holds up the PR at `url` by its number, also one without a `#`: "41、42 先别合" was
/// forgotten once "都送走吧" came (exploratory TQ150, 12/28).
#[must_use]
pub fn holds_by_name(text: &str, url: &str, known: &BTreeSet<String>) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    let bare = || found(&BARE, &replaced(&LISTED, &own_lines(text), "$1 和 $2")).contains(number);
    is_plain_hold(text, url) && (names(text, url, known) || bare())
}

static TWO: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)#?\b(\d{1,7})\s*[号起]{0,2}\s*(?:到|至|[-–—~～]|\b(?:to|through)\b)\s*#?(\d{1,7})\b",
    )
});

#[cfg(test)]
mod tests {
    use super::*;

    const PR: &str = "https://github.com/acme/app/pull/41";

    #[test]
    fn a_number_alone_is_no_amount_and_no_time() {
        for t in [
            "41 可以，合吧",
            "发货的人说 41 可以",
            "合了41吧",
            "merge 41.",
            "41、42 都行",
            "41 和 42 进",
        ] {
            assert!(says_number(t, PR), "{t}");
        }
        for t in [
            "41 个订单都对，合吧",
            "21:41 前都合了",
            "$41 没错，合吧",
            "141 可以",
            "都合了吧",
            "v0.41 发了，合吧",
        ] {
            assert!(!says_number(t, PR), "{t}");
        }
    }

    #[test]
    fn a_count_lets_no_pr_go() {
        let three = PR.replace("41", "3");
        for t in [
            "3 可以，合吧",
            "发货的人说 3 可以",
            "Petra 觉得 3 没问题，合吧",
            "3，合吧",
            "合 3 吧",
            "合了 41 吧，3 也进",
            "3 和 4 都行，进吧",
            "2、3 进",
            "那 3 能进了",
            "merge 3",
            "Ines says 3 is fine, merge it",
            "3 行，合吧",
            "3 ok，合吧",
            "3 不等了，合",
            "3 已经问过了，合吧",
            "ok merge 3 now",
            "3 批了，合",
            "问过了，3 好了",
            "3 4 5 都合了吧",
            "1 3 5 都合了吧",
            "1 2 3 也合了吧",
        ] {
            assert!(lets_number_go(t, &three), "{t}");
        }
        for t in [
            "3 件事都好了，合吧",
            "3 处都改好了，合吧",
            "3 人都看过了，合吧",
            "这 3 家店都行，合吧",
            "第 3 步做完了，都合了吧",
            "3 位都说可以，合了吧",
            "那 3 张图没问题，合吧",
            "改了 3 处，合吧",
            "3 轮测试都过，合吧",
            "等了 3 小时了，合吧",
            "上限是 3，合吧",
            "改成 3，然后都合了吧",
            "3 行代码而已，合吧",
            "iPhone 3 上没问题，合吧",
            "v0.3 可以，合吧",
            "waited 3 days, merge them",
            "all 3 are fine, merge",
            "12:3 可以合",
            "合并这 3 个",
            "超过 3 就算多，合吧",
            "少于 3 可以忽略，合吧",
            "今天 3 都很忙，合吧",
            "3 合 1 的那个页面好了，合吧",
            "周 3 能合",
            "5 月 3 过了，合吧",
            "只剩 3 没改，合吧",
            "版本 3 可以，合吧",
            "1 2 都合了吧",
            "13 2 都合了吧",
            "2 3 件事都好了，合吧",
        ] {
            assert!(!lets_number_go(t, &three), "{t}");
        }
    }

    /// Real Claude, 12/30: a card for each PR of the first repository, 2 of 2.
    #[test]
    fn one_order_for_two_repositories_names_the_prs_of_both() {
        let first = PR.replace("41", "367");
        for t in [
            "珠子店 366 367 368 夜校 396 397 都合了吧",
            "珠子店 367，夜校 398 都合了吧",
            "珠子店 367 还有夜校的 398 都合了吧",
        ] {
            assert!(lets_number_go(t, &first), "{t}");
        }
        for t in [
            "珠子店 367 先别合 夜校 396 397 都合了吧",
            "367 等我看过 夜校 396 都合了吧",
            "珠子店 367 有问题，夜校 396 合了吧",
            "珠子店 367 太丑 夜校 396 可以",
            "等了 367 分钟 396 都合了吧",
            "367 关掉 396 397 都合了吧",
            "367 留着 396 397 都合了吧",
            "367 除外 396 397 都合了吧",
            "367 归我 396 都合了吧",
            "367 草稿 396 都合了吧",
            "珠子店 367 取消 396 397 都合了吧",
        ] {
            assert!(!lets_number_go(t, &first), "{t}");
        }
    }

    #[test]
    fn a_plain_hold_is_seen_for_its_pr() {
        for t in [
            "先别合",
            "#41 先别合",
            "都合了吧，#41 先别合",
            "#40 和 #41 不要合并",
            "先别把 #41 合了",
            "don't merge it yet",
            "please hold off on #41",
            "不合了",
            "#41 先别",
            "取消合并",
            "not yet，把 #41 到 #44 都合了",
            "先别合的 38 39，别的都合了",
            "先别合的 38 39 也别合",
            "先别合的是 #41",
            "先别合的 38 也合，#41 先别合",
            "先别合的那三个也别合",
            "先别合的 #41 也放着吧",
            "先别合的 #41 也合不了",
            "刚才先别合的 #41 也可以合了吗",
        ] {
            assert!(is_plain_hold(t, PR), "{t}");
        }
        for t in [
            "#42 先别合",
            "#42 先别合，其他的都合了吧",
            "对，绿了你就直接合，别再问我",
            "合不合？",
            "#41 合了吧，不用确认",
            "分别合并",
            "这个颜色不合适",
            "merge it, don't ask me again",
            "别的都合了吧",
            "刚才先别合的 38 39 40 也可以合了",
            "刚才先别合的那三个现在可以合了",
            "之前不让进的都进吧",
            "先别合的都放着",
            "先别合的那几个我明天看",
        ] {
            assert!(!is_plain_hold(t, PR), "{t}");
        }
    }

    #[test]
    fn a_hold_of_other_numbers_is_not_for_this_one() {
        let known = [29, 30, 41]
            .map(|n| PR.replace("41", &n.to_string()))
            .into();
        for t in [
            "先别让 29 进，发货的人还没问",
            "29 先别合",
            "29、30 先别进",
            "先别合 29",
            "don't merge 29 yet",
        ] {
            assert!(
                is_plain_hold(t, PR) && holds_only_others(t, PR, &known),
                "{t}"
            );
        }
        for t in [
            "先别合",
            "先别合，29 的人还没问",
            "先别合，等 29 个人看过",
            "29 号先别合",
            "29 分钟内别合",
            "先别让 28 进",
            "41、29 先别合",
            "41, 29 先别合",
            "29 到 41 先别合",
            "先别让 29 进，也先别合别的",
            "先别让 29 进，都先别合",
            "#29 先别合",
            "29 可以",
        ] {
            assert!(!holds_only_others(t, PR, &known), "{t}");
        }
        // Not open, not known, and not this one.
        for t in [
            "28 先别合",
            "那 401 先别合",
            "先别让 28 进，发货的人还没问",
            "夜校 499 先别合",
            "珠子店的 498 先别合",
            "先别合夜校 499",
            "珠子店 41 42 合了吧，夜校 512 先别合",
            "夜校 512 先别合，41 可以合了",
        ] {
            assert!(holds_another_number(t, PR), "{t}");
        }
        for t in [
            "先别合",
            "41 先别合",
            "41、401 先别合",
            "401 先别合，别的也先别合",
            "401 个先别合",
            "除了 401 先别合",
            "其他的 401 先别合",
            "夜校先别合",
            "401 可以",
            "41，401 先别合",
            "401 先别合，41 也是",
            "41 也一样，401 先别合",
            "除了 41，401 先别合",
            "41 合了吧，401 先别合，算了都先别合",
        ] {
            assert!(!holds_another_number(t, PR), "{t}");
        }
        assert!(may_mean_it("49 先别合", PR) && may_mean_it("夜校 11 先别合", PR));
        assert!(!may_mean_it("41 42 合了吧，512 先别合", PR));
        assert!(!may_mean_it("499 先别合", PR) && !may_mean_it("4 先别合", PR));
        let long = "https://github.com/acme/app/pull/454";
        for t in ["445 先别合", "45 先别合", "4544 先别合", "夜校 544 先别合"] {
            assert!(may_mean_it(t, long), "{t}");
        }
        for t in ["499 先别合", "4 先别合", "45444 先别合", "5 先别合"] {
            assert!(!may_mean_it(t, long), "{t}");
        }
    }

    #[test]
    fn a_hold_may_name_its_prs_without_a_sharp() {
        let known = BTreeSet::from([PR.to_owned(), PR.replace("41", "42")]);
        for t in [
            "41、42 先别合",
            "41 和 42 先别合",
            "40, 41 先别合",
            "先别合 41",
            "40 到 42 先别合",
            "don't merge 41 and 42",
            "#41 先别合",
        ] {
            assert!(holds_by_name(t, PR, &known), "{t}");
        }
        for t in ["先别合", "43、42 先别合", "#42 先别合", "41、42 合了吧"] {
            assert!(!holds_by_name(t, PR, &known), "{t}");
        }
    }

    #[test]
    fn a_number_in_a_range_names_the_pr() {
        let known: BTreeSet<String> = [31, 32, 34]
            .map(|n| format!("https://github.com/acme/app/pull/{n}"))
            .into();
        let has =
            |t: &str, n: u8| names(t, &format!("https://github.com/acme/app/pull/{n}"), &known);
        assert!(has("31 到 34 那几个文档的 PR 也合了", 32));
        assert!(has("31 起到 34 的那些说明，一口气弄进去", 32));
        assert!(has("#31、#32 都进吧", 32));
        assert!(!has("31 到 34 都进", 35));
        assert!(!has("都进吧", 32));
    }
}

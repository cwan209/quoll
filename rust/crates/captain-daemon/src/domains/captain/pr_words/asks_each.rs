//! "珠子店的 #201、#203、#204 也还没合。这三个还要照原来说的，通过后就合吗？", "对，那三个照旧，过了就合": the model read
//! that right, and two cards asked for it again, as a question that names several PRs counted for none (real
//! Claude, 12/30).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::{matches, names, regex, speaks_of_merging};

/// A yes that begins the answer.
static YES: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)^\s*(?:对|嗯|好|是|行|可以|要|没错|当然|照旧|照常|都?合|(?:yes|yep|yeah|sure|ok|okay|right)\b)",
    )
});
/// "通过后就合吗". "合适" is none.
static MERGE: LazyLock<Option<Regex>> = LazyLock::new(|| regex(r"合(?:吗|吧|了|掉|进|并|[？?])"));
/// "不用改，就这样合吧" to "要我这样改 #1、#2 的说明，通过后合并吗？" is a yes to the merge that begins with a no.
static SAYS_MERGE: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"(?i)合(?:吧|了|掉|进|并|$|[，。,.!！])|\bmerge\b"));
/// Of some of them, or it may be. A number is one too.
static OF_SOME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)[0-9第前后最只仅除另的]|其[他余它]|别的|[这那一]个|一半|部分|一些|\b(?:one|only|first|last|rest|others?|except|but)\b",
    )
});
/// How many they speak of.
static HOW_MANY: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(r"(?i)([两俩二三四五六七八九2-9])\s*(?:个|篇|条|pr)|\b(both|two|three|four|five|six)\b")
});
/// Of some that it does not name: "三个里先合一个" and "对，不过最后那个别合" were a yes for each (exploratory TQ175,
/// 12/30).
static UNNAMED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)最[后前上下]|[前后头][一两几三面]|第[一二三四五]|[先只就里][^，。,.]{0,3}[一两几]个|只合|一半|部分|一些|\b(?:only|first|last|except|but|one of|some)\b",
    )
});

/// "就这两个" and "只合这三个" to a question about just as many: all of them, though "就…两个" may be some.
static JUST_THESE: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r"^\s*(?:对[，, ]*)?[就只](?:是|合|要)?[这那][^，。,.]个"));

fn how_many(text: &str) -> Option<usize> {
    let hit = HOW_MANY.as_ref()?.captures(text)?;
    let word = hit.get(1).or_else(|| hit.get(2))?.as_str().to_lowercase();
    Some(match word.as_str() {
        "两" | "俩" | "二" | "2" | "both" | "two" => 2,
        "三" | "3" | "three" => 3,
        "四" | "4" | "four" => 4,
        "五" | "5" | "five" => 5,
        "六" | "6" | "six" => 6,
        "七" | "7" => 7,
        "八" | "8" => 8,
        _ => 9,
    })
}

/// Whether `answer` is for each PR that `question`, a text of Quoll's in the chat, asks about whether to merge,
/// and the one at `url` is of them. It says which PRs are meant and no more: whether the answer is an order
/// is for the model, as the question may be put the other way round ("也先别合吗？", "不用，那三个照旧"). Only the
/// paragraph with the last question counts: above it stand others, and a list of what is open is none. Where that
/// one names no PR and says how many it means ("你要合并的是这两个，还是…？"), they are those of the paragraph above,
/// if it names just as many (real Claude, 12/31).
#[must_use]
pub fn is_for_each_asked(
    question: &str,
    answer: &str,
    url: &str,
    known: &BTreeSet<String>,
) -> bool {
    let mut parts = question.trim().rsplit("\n\n");
    let Some(last) = parts.find(|p| p.contains(['?', '？'])) else {
        return false;
    };
    let asks = speaks_of_merging(last) || matches(&MERGE, last);
    let count = |part: &str| known.iter().filter(|u| names(part, u, known)).count();
    let above = parts
        .next()
        .filter(|above| count(last) == 0 && how_many(last) == Some(count(above)));
    let told = above.unwrap_or(last);
    let named = count(told);
    let agrees = match how_many(answer) {
        Some(n) => n == named,
        None => {
            matches(&YES, answer)
                || matches(&SAYS_MERGE, answer) && !matches(&OF_SOME, &answer.replace("说的", ""))
        }
    };
    let unnamed = matches(&UNNAMED, answer)
        && !answer.contains(|c: char| c.is_ascii_digit())
        && !matches(&JUST_THESE, answer);
    asks && agrees && !unnamed && names(told, url, known)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PR: &str = "https://github.com/acme/site/pull/41";

    fn of(n: u32) -> String {
        PR.replace("41", &n.to_string())
    }

    #[test]
    fn a_yes_is_for_each_that_the_question_names() {
        let link = |n: u32| format!("[#{n}]({})", of(n));
        let known: BTreeSet<String> = [40, 41, 42, 43].map(of).into();
        let above = format!("好，{} 先不合，检查通过了也不合。", link(40));
        let three = format!(
            "{above}\n\n珠子店的 {}、{}、{} 也还没合，我一并停下。这三个还要照原来说的，通过后就合吗？",
            link(41),
            link(42),
            link(43)
        );
        let is = |q: &str, a: &str, n: u32| is_for_each_asked(q, a, &of(n), &known);
        for yes in [
            "对，那三个照旧，过了就合",
            "嗯，过了就合",
            "yes, all three",
            "那三个照旧",
        ] {
            assert!(is(&three, yes, 41) && is(&three, yes, 43), "{yes}");
            assert!(!is(&three, yes, 40), "{yes}");
        }
        for no in ["对，那两个照旧，过了就合", "#42 可以合", "先等等"] {
            assert!(!is(&three, no, 41), "{no}");
        }
        // Real Claude, 12/30: both cost a card, three PRs each.
        let other_way = format!(
            "{above}\n\n珠子店的 {}、{}、{} 也先别合吗？你回我之前，这三个我也不动。",
            link(41),
            link(42),
            link(43)
        );
        let change = format!(
            "{above}\n\n要我这样改 {}、{}、{} 的说明，推到这三个 PR 上，通过后合并吗？",
            link(41),
            link(42),
            link(43)
        );
        assert!(is(&other_way, "不用，那三个照旧，过了就合", 41));
        assert!(!is(&other_way, "不用，那三个照旧，过了就合", 40));
        for yes in [
            "不用改，就这样合吧",
            "不改了，按你说的合并",
            "no, just merge",
        ] {
            assert!(is(&change, yes, 41) && is(&change, yes, 43), "{yes}");
            assert!(!is(&change, yes, 40), "{yes}");
        }
        for some in [
            "不用改，第一个合吧",
            "不用改，42 合了吧",
            "不用改，夜校的合吧",
            "no, merge only the first",
            "不用改",
        ] {
            assert!(!is(&change, some, 41), "{some}");
        }
        for some in [
            "三个里先合一个",
            "对，不过最后那个别合",
            "好，合前两个",
            "好，先合一个看看",
            "yes, but only the first",
        ] {
            assert!(!is(&three, some, 41), "{some}");
        }
        for all in ["好，三个都合", "对，只要检查过了就合", "可以，除了 42"] {
            assert!(is(&three, all, 41), "{all}");
        }
        // Real Claude, 12/31: the model read "就这两个" right, and a card asked again.
        let which = format!(
            "“3” 我对不上，所以什么都还没合并。刚才问的只有两个：夜校的 {} 和 {}。\n\n你要合并的是这两个，还是另外还有一个？有的话是哪个仓库的几号？",
            link(41),
            link(42)
        );
        for yes in ["就这两个", "对，就这两个", "只合这两个", "对，这两个"] {
            assert!(is(&which, yes, 41) && is(&which, yes, 42), "{yes}");
            assert!(!is(&which, yes, 43), "{yes}");
        }
        for no in [
            "就这三个",
            "就这一个",
            "只合前两个",
            "就里面那一个",
            "先等等",
        ] {
            assert!(!is(&which, no, 41), "{no}");
        }
        let one_more = which.replace("刚才问的", &format!("{} 不算，刚才问的", link(43)));
        assert!(!is(&one_more, "就这两个", 41));
        let list = format!("还开着：\n- {}\n- {}", link(41), link(42));
        assert!(!is(&list, "好，合吧", 41));
        let other = format!("{} 和 {} 的说明要改短吗？", link(41), link(42));
        assert!(!is(&other, "好，合吧", 41));
    }
}

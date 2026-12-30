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
/// How many they speak of.
static HOW_MANY: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(r"(?i)([两俩二三四五六七八九2-9])\s*(?:个|篇|条|pr)|\b(both|two|three|four|five|six)\b")
});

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

/// Whether `answer` is for each PR that `question`, a text of Quoll's in the chat, asks at its end whether to merge,
/// and the one at `url` is of them. Only the paragraph with the question counts: above it stand others, and
/// a list of what is open is no question.
#[must_use]
pub fn is_for_each_asked(
    question: &str,
    answer: &str,
    url: &str,
    known: &BTreeSet<String>,
) -> bool {
    let Some(last) = question.trim().rsplit("\n\n").next() else {
        return false;
    };
    let asks = last.trim_end().ends_with(['?', '？'])
        && (speaks_of_merging(last) || matches(&MERGE, last));
    let named = known.iter().filter(|u| names(last, u, known)).count();
    let agrees = match how_many(answer) {
        Some(n) => n == named,
        None => matches(&YES, answer),
    };
    asks && agrees && names(last, url, known)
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
        let list = format!("还开着：\n- {}\n- {}", link(41), link(42));
        assert!(!is(&list, "好，合吧", 41));
        let other = format!("{} 和 {} 的说明要改短吗？", link(41), link(42));
        assert!(!is(&other, "好，合吧", 41));
    }
}

//! Which PR a text of the person names: by its address, as "#41", in a range, or by the bare number.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::ranges::in_full;
use super::{own_lines, prs_by_number, regex, replaced, urls};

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

/// Whether `text` names the PR at `url`, with a `#` or without.
#[must_use]
pub fn speaks_of(text: &str, url: &str, known: &BTreeSet<String>) -> bool {
    names(text, url, known) || says_number(text, url)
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

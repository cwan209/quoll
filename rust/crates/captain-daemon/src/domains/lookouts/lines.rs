//! What is new on a page since the last look. Most pages say the same for hours but for a clock or a
//! counter, and a model asked about each of those would be paid for nothing. Pure functions.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

/// Times of day and "5 minutes ago": they move by themselves.
static MOVING: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)
        \b\d{1,2}:\d{2}(:\d{2})?(\.\d+)?\s*(am|pm|utc|gmt|z)?\b
        | \b(\d+|an?|a\ few)\s*(s|secs?|seconds?|m|mins?|minutes?|h|hrs?|hours?|d|days?|w|weeks?|months?)\b(\s*ago)?
        | \bjust\ now\b
        | (\d+|几)\s*(秒|分钟|分|小时|天|周|个月)(钟)?(前)?
        | 刚刚",
    )
    .ok()
});

/// A line with everything that moves by itself taken out.
fn still(line: &str) -> String {
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    match &*MOVING {
        Some(re) => re.replace_all(&line, "·").into_owned(),
        None => line,
    }
}

/// The lines of a page's text that are worth comparing, each once.
pub fn lines(text: &str) -> Vec<String> {
    let mut had = HashSet::new();
    text.lines()
        .map(still)
        .filter(|l| l.chars().any(char::is_alphanumeric))
        .filter(|l| had.insert(l.clone()))
        .collect()
}

/// A line without its digits: two values of one counter look the same.
pub fn shape(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for c in line.chars() {
        if c.is_ascii_digit() || matches!(c, '.' | ',') {
            if !out.ends_with('#') {
                out.push('#');
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
pub enum News {
    Nothing,
    /// Only counters that never meant anything so far.
    Counters,
    Changed,
}

pub fn news(before: &[String], now: &[String], noise: &[String]) -> News {
    let (old, new): (HashSet<_>, HashSet<_>) = (before.iter().collect(), now.iter().collect());
    let mut differ = old.symmetric_difference(&new).peekable();
    if differ.peek().is_none() {
        return News::Nothing;
    }
    if differ.all(|l| noise.contains(&shape(l))) {
        News::Counters
    } else {
        News::Changed
    }
}

/// The counters among the lines that changed, once a model said that nothing happened. A line that
/// names something known is none: its next change may matter.
pub fn counters(before: &[String], now: &[String], keys: &[&str]) -> Vec<String> {
    let gone: HashSet<String> = (before.iter().filter(|l| !now.contains(l)))
        .map(|l| shape(l))
        .collect();
    now.iter()
        .filter(|l| !before.contains(l) && !keys.iter().any(|k| l.contains(k)))
        .map(|l| shape(l))
        .filter(|s| s.contains('#') && gone.contains(s))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str =
        "Incidents\n\n#481 Images slow   opened 12 minutes ago\nUpdated 14:02:11 UTC\n1,204 online";

    #[test]
    fn clocks_and_ages_are_no_news() {
        let later = PAGE
            .replace("12 minutes ago", "1 hour ago")
            .replace("14:02:11", "9:07");
        assert_eq!(news(&lines(PAGE), &lines(&later), &[]), News::Nothing);
        assert_eq!(lines("刚刚 更新\n3 分钟前 更新").len(), 1);
    }

    #[test]
    fn a_new_line_and_one_that_went_are_news() {
        let more = format!("{PAGE}\n#482 Checkout fails");
        assert_eq!(news(&lines(PAGE), &lines(&more), &[]), News::Changed);
        assert_eq!(news(&lines(&more), &lines(PAGE), &[]), News::Changed);
    }

    #[test]
    fn a_counter_is_learnt_once_but_never_a_line_about_something_known() {
        let (a, b) = (lines(PAGE), lines(&PAGE.replace("1,204", "987")));
        assert_eq!(news(&a, &b, &[]), News::Changed);
        let noise = counters(&a, &b, &["#481"]);
        assert_eq!(noise, ["# online"]);
        assert_eq!(news(&a, &b, &noise), News::Counters);

        let (a, b) = (
            lines("#482 3% of orders fail"),
            lines("#482 40% of orders fail"),
        );
        assert_eq!(counters(&a, &b, &["#482"]), Vec::<String>::new());
    }
}

//! A verdict in words, the same on every page: the protocol's `pass` / `partial` / `fail` stood in
//! capitals in the Chinese UI, and a result the person accepted read as one that passed (12/22).

use super::asks::verdict::check_line;
use crate::{t, tf};

/// What the daemon writes before the findings of a result the person took as it is
/// (`verify/service/taken.rs`, keep the two in step).
const ACCEPTED: &str = "Accepted as is by the person. The check had found:";

/// What the daemon writes before the tests that finished a subtask (`verify/service/by_tests.rs`).
pub const TESTS_PASSED: &str = "tests passed: ";

/// `通过 6/6`, `部分通过 5/6`, `没过 1/3`.
#[must_use]
pub fn words(result: &str, passed: Option<u32>, total: Option<u32>) -> String {
    let word = match result {
        _ if accepted(result, passed, total) => t!("按现状接受", "Accepted as is"),
        "pass" => t!("通过", "Passed"),
        "partial" => t!("部分通过", "Partly passed"),
        "fail" => t!("没过", "Failed"),
        other => other,
    };
    match (passed, total) {
        (Some(p), Some(n)) => format!("{word} {p}/{n}"),
        _ => word.to_owned(),
    }
}

/// Accepting is recorded as a pass that keeps the check's own score, and no check passes with a
/// criterion missing.
#[must_use]
pub fn accepted(result: &str, passed: Option<u32>, total: Option<u32>) -> bool {
    result == "pass" && matches!((passed, total), (Some(p), Some(n)) if p < n)
}

/// A verdict's summary; the daemon's English line over an accepted one is said in our words.
#[must_use]
pub fn summary(s: &str) -> String {
    let s = &signs(s.trim());
    s.strip_prefix(ACCEPTED).map_or_else(
        || s.to_owned(),
        |found| {
            let found = found.trim();
            tf!(
                "你按现状接受了。当时的检查写着：\n{found}",
                "You accepted it as is. The check had said:\n{found}"
            )
        },
    )
}

/// The verifier's report form in our signs: `- [pass] x` is `✓ x`, `Details:` is a word of the
/// form, and "all N criteria hold" its fixed sentence (`verify/service/findings.rs`).
#[must_use]
pub fn signs(s: &str) -> String {
    let line = |l: &str| {
        if let Some(c) = check_line(l) {
            return format!("{} {}", c.mark.sign().0, c.text);
        }
        let l = &form_words(l);
        if let Some(rest) = l.strip_prefix("Details:") {
            return format!("{}{rest}", t!("依据：", "Details:"));
        }
        let all = l
            .strip_prefix("all ")
            .and_then(|r| r.trim_end_matches('.').strip_suffix(" criteria hold"))
            .filter(|n| n.parse::<u32>().is_ok());
        all.map_or_else(
            || l.to_owned(),
            |n| tf!("{n} 条完成条件都满足", "all {n} criteria hold"),
        )
    };
    s.lines().map(line).collect::<Vec<_>>().join("\n")
}

/// The words the daemon has every verifier write in English, whatever the task's language, since it
/// reads them: a Chinese verdict had "Tried …: held" and "Decision 1: not touched" in it (12/31).
fn form_words(l: &str) -> String {
    // In English they stay as written.
    if t!("中", "en") == "en" {
        return l.to_owned();
    }
    let l = numbered(
        l,
        ("Decision ", "决定"), // lang: as-is
        &[
            ("not touched", "没涉及"), // lang: as-is
            ("kept", "照做了"),        // lang: as-is
            ("against", "没照做"),     // lang: as-is
        ],
    );
    let l = numbered(
        &l,
        ("Cut off ", "没显示全的地方"),                 // lang: as-is
        &[("meant so", "有意的"), ("fault", "有问题")], // lang: as-is
    );
    tried(&l).unwrap_or(l)
}

/// `Decision 1: kept, sorted` → `决定 1：照做了，sorted`, wherever it stands in the line.
fn numbered(l: &str, (name, zh): (&str, &str), says: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(l.len());
    let mut rest = l;
    while let Some((before, from)) = rest.split_once(name) {
        out.push_str(before);
        let digits = from.trim_start_matches(|c: char| c.is_ascii_digit());
        let n = &from[..from.len() - digits.len()];
        let said = digits.trim_start_matches(['*', ':', ' ']);
        let known = says.iter().find_map(|(en, zh)| {
            let after = said.strip_prefix(en)?;
            Some((zh, after))
        });
        if let Some((word, after)) = known.filter(|_| !n.is_empty()) {
            out.extend([zh, " ", n, "：", word]); // lang: as-is
            rest = comma(&mut out, after);
        } else {
            out.push_str(name);
            rest = from;
        }
    }
    out + rest
}

/// `- Tried a full disk: held, nothing moved`.
fn tried(l: &str) -> Option<String> {
    let bare = l.trim_start_matches(['-', '*', ' ']);
    let lead = &l[..l.len() - bare.len()];
    let what = bare.strip_prefix("Tried ")?;
    let says = [
        (": held", "没问题"),             // lang: as-is
        (": fault", "出了问题"),          // lang: as-is
        (": accepted", "你说过可以这样"), // lang: as-is
    ];
    let (at, en, zh) = says
        .iter()
        .filter_map(|(en, zh)| Some((what.find(en)?, en, zh)))
        .min()?;
    let mut out = format!("{lead}试过{}：{zh}", &what[..at]); // lang: as-is
    let rest = comma(&mut out, &what[at + en.len()..]);
    Some(out + rest)
}

/// The comma after a word of the form, as Chinese has it; what is left of `after`.
fn comma<'a>(out: &mut String, after: &'a str) -> &'a str {
    after.strip_prefix(", ").map_or(after, |rest| {
        out.push('，'); // lang: as-is
        rest
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_accepted_result_does_not_read_as_passed() {
        assert_eq!(words("pass", Some(6), Some(6)), "通过 6/6");
        assert_eq!(words("pass", Some(5), Some(6)), "按现状接受 5/6");
        assert_eq!(words("partial", Some(5), Some(6)), "部分通过 5/6");
        assert_eq!(words("fail", None, None), "没过");
        assert!(summary(&format!("{ACCEPTED}\nno tests ran")).starts_with("你按现状接受了"));
        assert_eq!(summary(" fine \n"), "fine");
        assert_eq!(
            summary("- [pass] a\n- [fail] b: c\n\nDetails: ran it"),
            "✓ a\n✗ b: c\n\n依据： ran it"
        );
    }

    #[test]
    fn the_words_of_the_form_are_said_in_chinese() {
        let said = "Details: 看过。决定：Decision 1: not touched, 没有页面；Decision 3: kept，照计划\n\
                    - Tried 目标没有写权限: held, 原件没动\nTried 点两下: fault, 多了一条\n\
                    Cut off 2: meant so, 能左右滑\nDecision making is hard. Decision 4 stays.";
        assert_eq!(
            summary(said),
            "依据： 看过。决定：决定 1：没涉及，没有页面；决定 3：照做了，照计划\n\
             - 试过目标没有写权限：没问题，原件没动\n试过点两下：出了问题，多了一条\n\
             没显示全的地方 2：有意的，能左右滑\nDecision making is hard. Decision 4 stays."
        );
    }

    #[test]
    fn the_daemon_still_writes_the_line_we_read() {
        let src = include_str!("../../../captain-daemon/src/domains/verify/service/taken.rs");
        assert!(src.contains(ACCEPTED));
    }
}

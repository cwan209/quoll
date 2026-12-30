//! What the speech model wrote, brought into the shape a person would have typed.
//!
//! Only spelling is changed, never a guess at what was meant: a number the model misheard stays
//! wrong here, and the app compares it with the pull requests it knows.

/// The model's text, tidied: PR numbers in digits, names spelled as they are written.
#[must_use]
pub fn tidy(text: &str, names: &[String]) -> String {
    let text = text.trim();
    if is_the_list(text, names) {
        return String::new();
    }
    spell_names(&pr_digits(text), names)
}

/// The names are given to the model as a hint, and at times it writes the hint down as if it had
/// been said.
fn is_the_list(text: &str, names: &[String]) -> bool {
    /// Letters in a row that nobody says in just this order.
    const LONG: usize = 40;
    let bare = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let said: String = bare(text).chars().take(LONG).collect();
    said.chars().count() == LONG && bare(&names.join("")).contains(&said)
}

/// `PR 二七三一` and `PR两千七百一十五` in digits. Other numbers stay as they were said.
fn pr_digits(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = next_pr(rest) {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let number = tail.trim_start();
        let run: String = number.chars().take_while(|c| place(*c).is_some()).collect();
        let next = number[run.len()..].chars().next();
        match value(&run).filter(|_| !next.is_some_and(counts)) {
            Some(n) => {
                out.push(' ');
                out.push_str(&n.to_string());
                rest = &number[run.len()..];
            }
            None => rest = tail,
        }
    }
    out.push_str(rest);
    out
}

/// Where the text goes on after the next `PR` that stands as a word of its own.
fn next_pr(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(1))
        .find(|&i| {
            bytes[i..i + 2].eq_ignore_ascii_case(b"pr")
                && !(i > 0 && bytes[i - 1].is_ascii_alphanumeric())
                && !bytes.get(i + 2).is_some_and(u8::is_ascii_alphanumeric)
        })
        .map(|i| i + 2)
}

/// `两三个`, `二十个`: an amount, not a number that names something.
fn counts(c: char) -> bool {
    "个条天次遍份些".contains(c)
}

enum Place {
    Digit(u32),
    Unit(u32),
}

fn place(c: char) -> Option<Place> {
    Some(match c {
        '零' | '〇' => Place::Digit(0),
        '一' | '幺' => Place::Digit(1),
        '二' | '两' => Place::Digit(2),
        '三' => Place::Digit(3),
        '四' => Place::Digit(4),
        '五' => Place::Digit(5),
        '六' => Place::Digit(6),
        '七' => Place::Digit(7),
        '八' => Place::Digit(8),
        '九' => Place::Digit(9),
        '十' => Place::Unit(10),
        '百' => Place::Unit(100),
        '千' => Place::Unit(1_000),
        '万' => Place::Unit(10_000),
        _ => return None,
    })
}

/// The number written `二七三一` or `两千七百三十一`. One character alone is more often a word (`一下`).
fn value(run: &str) -> Option<u32> {
    let places: Vec<Place> = run.chars().filter_map(place).collect();
    if places.len() < 2 || places.len() > 9 {
        return None;
    }
    if !places.iter().any(|p| matches!(p, Place::Unit(_))) {
        return places.iter().try_fold(0u32, |n, p| match p {
            Place::Digit(d) => n.checked_mul(10)?.checked_add(*d),
            Place::Unit(_) => None,
        });
    }
    let (mut total, mut digit) = (0u32, None);
    let mut last = u32::MAX;
    for p in &places {
        match p {
            Place::Digit(0) => {}
            // Two digits in a row between units: `二两千`, a slip of the model.
            Place::Digit(_) if digit.is_some() => return None,
            Place::Digit(d) => digit = Some(*d),
            Place::Unit(u) => {
                if *u >= last {
                    return None;
                }
                last = *u;
                total = total.checked_add(digit.take().unwrap_or(1).checked_mul(*u)?)?;
            }
        }
    }
    // `两千七`: 2700 or 2007, so it is left alone.
    match digit {
        Some(_) if last > 10 && !run.contains(['零', '〇']) => None,
        Some(d) => total.checked_add(d),
        None => Some(total),
    }
}

/// `Repo Watcher` for `repo-watcher`: names of several words, written as they are spelled.
fn spell_names(text: &str, names: &[String]) -> String {
    /// Fewer letters than this may be ordinary words.
    const LETTERS: usize = 8;
    let mut out = text.to_owned();
    for name in names {
        let words: Vec<&str> = name.split(['-', '_']).collect();
        let letters = name.chars().filter(char::is_ascii_alphanumeric).count();
        if words.len() > 1 && letters >= LETTERS && words.iter().all(|w| !w.is_empty()) {
            out = spell(&out, name, &words.join(" "));
        }
    }
    // Spoken alike, and the model takes the other one even when it is given the name (Mac mini,
    // 12/30). Where daemons are talked about, nobody means a demon.
    for (name, said) in [("daemon", "demon"), ("tokio", "tokyo")] {
        if names.iter().any(|n| n == name) {
            out = spell(&out, name, said);
        }
    }
    out
}

/// `text` with "…" for a PR number at its end that may go on: "PR 27" becomes PR 2715 with the next
/// words, and a number that stood there for a moment is read as the one meant.
#[must_use]
pub fn unfinished(text: &str) -> String {
    /// "To" is how the model hears the "two" of "twenty-seven" or "two thousand" that is to come.
    const SAID: &[&str] = &[
        "to", "too", "two", "one", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        "zero", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
        "hundred", "thousand", "eleven", "twelve", "and",
    ];
    let low = text.to_ascii_lowercase();
    let Some(at) = low.rfind("pr") else {
        return text.to_owned();
    };
    let ends_word = |c: char| !c.is_ascii_alphanumeric();
    let number = |w: &str| {
        SAID.contains(&w)
            || w.chars()
                .all(|c| c.is_ascii_digit() || "零一二三四五六七八九十百千两".contains(c))
    };
    let after = low.get(at + 2..).unwrap_or_default();
    let mut words = after.split([' ', '-']).filter(|w| !w.is_empty()).peekable();
    let alone = low
        .get(..at)
        .is_none_or(|b| b.is_empty() || b.ends_with(ends_word));
    if alone && words.peek().is_some() && words.all(number) {
        format!("{} …", text.get(..at + 2).unwrap_or_default())
    } else {
        text.to_owned()
    }
}

/// Two pieces of one speech. Chinese ones need nothing between them.
#[must_use]
pub fn join(before: &str, after: &str) -> String {
    let (before, after) = (before.trim_end(), after.trim_start());
    let space = before.ends_with(|c: char| c.is_ascii() && !"([/".contains(c))
        && after.starts_with(|c: char| c.is_ascii_alphanumeric());
    format!("{before}{}{after}", if space { " " } else { "" })
}

fn spell(text: &str, name: &str, said: &str) -> String {
    // ASCII only, so the lower-case copy has the same places.
    let low = text.to_ascii_lowercase();
    let said = said.to_ascii_lowercase();
    let inside = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    let whole = |at: usize| {
        let before = at.checked_sub(1).and_then(|i| low.as_bytes().get(i));
        !inside(before) && !inside(low.as_bytes().get(at + said.len()))
    };
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (at, _) in low.match_indices(&said).filter(|(at, _)| whole(*at)) {
        out.push_str(&text[from..at]);
        out.push_str(name);
        from = at + said.len();
    }
    out.push_str(&text[from..]);
    out
}

/// The PR numbers in a text, each once, for the app to compare with those it knows.
#[must_use]
pub fn pr_numbers(text: &str) -> Vec<u32> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = next_pr(rest) {
        rest = &rest[at..];
        let number = rest.trim_start_matches([' ', '#']);
        let digits: String = number.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(n) = digits.parse()
            && !found.contains(&n)
        {
            found.push(n);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        [
            "Quoll",
            "repo-watcher",
            "GPUI",
            "daemon",
            "worktree",
            "schema",
            "Postgres",
            "blackbox test",
            "rebase",
            "merge",
            "plan_page.rs",
            "fix/voice-input",
        ]
        .map(String::from)
        .to_vec()
    }

    fn check(heard: &str, want: &str) {
        assert_eq!(tidy(heard, &names()), want);
    }

    /// What the model really wrote for synthetic voices (12/30).
    #[test]
    fn pr_numbers_come_out_in_digits() {
        check(
            "帮我把 PR 二七幺五 merge 了，然后看一下",
            "帮我把 PR 2715 merge 了，然后看一下",
        );
        check("PR两千七百一十五，不要合并", "PR 2715，不要合并");
        check(
            "别合并PR二六九八，那个 schema",
            "别合并PR 2698，那个 schema",
        );
        check("Don't merge PR 2715 yet.", "Don't merge PR 2715 yet.");
        check("PR 二十三和 pr 一百零五", "PR 23和 pr 105");
    }

    #[test]
    fn a_wrong_number_is_not_made_right() {
        check("PR 二九七一五 merge 了", "PR 29715 merge 了");
        check("P二两千七百一十五不要合并", "P二两千七百一十五不要合并");
    }

    #[test]
    fn other_numbers_stay_as_they_were_said() {
        for text in [
            "看一下这个 PR 一下",
            "这个 PR 一起合",
            "还有 PR 两三个",
            "PR 二十个",
            "PR 两千七",
            "第四百七十四行",
            "SPR 二七三一",
        ] {
            check(text, text);
        }
    }

    #[test]
    fn names_are_spelled_as_they_are_written() {
        check("Repo Watcher里面那个panel", "repo-watcher里面那个panel");
        check("MyRepo Watcher", "MyRepo Watcher");
        check("跑一遍 Blackbox test", "跑一遍 Blackbox test");
    }

    #[test]
    fn a_pr_number_waits_until_it_is_said() {
        assert_eq!(unfinished("Do not merge PR 27"), "Do not merge PR …");
        assert_eq!(unfinished("Merge PR twenty-seven"), "Merge PR …");
        assert_eq!(unfinished("Merge PR to"), "Merge PR …");
        assert_eq!(unfinished("先看PR两千七"), "先看PR …");
        for whole in [
            "merge the PR",
            "PR 2715 is red",
            "PR 2715 merge",
            "等 30",
            "一",
            "spr 12",
        ] {
            assert_eq!(unfinished(whole), whole);
        }
    }

    #[test]
    fn pieces_are_joined_as_they_would_be_written() {
        assert_eq!(join("Do this.", " Then that"), "Do this. Then that");
        assert_eq!(join("先看这个。", "PR 12"), "先看这个。PR 12");
        assert_eq!(join("", "Go"), "Go");
        assert_eq!(join("改 daemon", "的 log"), "改 daemon的 log");
    }

    #[test]
    fn a_demon_is_a_daemon_where_there_are_daemons() {
        let names = ["daemon".to_owned()];
        assert_eq!(tidy("看一下 demon 的 log", &names), "看一下 daemon 的 log");
        assert_eq!(tidy("demonstrate", &names), "demonstrate");
        assert_eq!(tidy("demon", &[]), "demon");
        let names = ["tokio".to_owned()];
        assert_eq!(tidy("the Tokyo runtime", &names), "the tokio runtime");
        assert_eq!(tidy("the office in Tokyo", &[]), "the office in Tokyo");
    }

    #[test]
    fn the_hint_written_down_as_speech_is_nothing_said() {
        check(&names().join(", "), "");
        check(&names()[1..9].join(" "), "");
        check("rebase 然后 merge", "rebase 然后 merge");
    }

    #[test]
    fn the_numbers_to_compare_with_known_prs() {
        assert_eq!(
            pr_numbers("合并 PR 2715 和 PR #2731，PR 2715 先"),
            [2715, 2731]
        );
        assert!(pr_numbers("PR 都合了，还有 474 行").is_empty());
    }
}

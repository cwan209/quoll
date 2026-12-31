//! "#3 到 #12" is ten PRs, and "11 个" counts eleven. A person whose work had grown to a dozen PRs
//! ordered them that way, clicked two cards that said so, and was refused three times (real Claude,
//! 12/25).

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::{all, regex};

/// "31 到 34 那几个文档的 PR 也合了": numbers of PRs, and not "3 到 5 行" (real Claude, 12/27). After "31-34 先别合"
/// all but the first and the last were merged with the rest.
static BARE_RANGE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)(^|[^\w#第周.:/-])(\d{1,7})\s*([到至]|[-–—~～]|\b(?:to|through|thru)\b)\s*(\d{1,7})(\s*(?:号|[这那都也合先别不的等]|prs?\b|(?:yet|are|should|can|until|now|please|first)\b|[，,、。]|$))",
    )
});

/// `text` with each PR of a range by its own number: the first and the last, and those between that
/// are among `known`. The numbers of a repository's issues lie between those of its PRs.
pub(super) fn in_full(text: &str, known: &BTreeSet<String>) -> String {
    static RANGE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        regex(
            r"(?i)(?:从\s*|\bfrom )?#(\d{1,7})\s*(?:一直)?(?:到|至|[-–—~～]|\b(?:to|through|thru)\b)\s*#?(\d{1,7})\b",
        )
    });
    let Some(range) = all(&RANGE) else {
        return text.to_owned();
    };
    let numbers = known
        .iter()
        .filter_map(|u| u.rsplit('/').next()?.parse().ok());
    let numbers: BTreeSet<u32> = numbers.collect();
    let text = all(&BARE_RANGE).map_or(Cow::Borrowed(text), |re| {
        re.replace_all(text, |c: &regex::Captures<'_>| {
            let is_pr = |n: &str| n.parse().is_ok_and(|n: u32| numbers.contains(&n));
            if is_pr(&c[2]) && is_pr(&c[4]) {
                format!("{}#{} {} #{}{}", &c[1], &c[2], &c[3], &c[4], &c[5])
            } else {
                c[0].to_owned()
            }
        })
    });
    let full = range.replace_all(&text, |c: &regex::Captures<'_>| {
        let (Ok(from), Ok(to)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) else {
            return c[0].to_owned();
        };
        if from >= to {
            return c[0].to_owned();
        }
        let mut prs = BTreeSet::from([from, to]);
        prs.extend(numbers.range(from..=to));
        let prs: Vec<String> = prs.iter().map(|n| format!("#{n}")).collect();
        prs.join("、")
    });
    full.into_owned()
}

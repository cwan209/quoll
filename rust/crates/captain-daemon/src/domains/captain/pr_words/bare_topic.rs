//! "55 你解决吧，先别合": the number of a PR without its `#`, as the subject of a message. Without a name the hold in it
//! was taken for one of everything, and two PRs ordered just before cost a card each (real Claude, 12/29).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::{all, matches, own_lines, prs_by_number, regex, urls};

/// The numbers a line begins with, and what is said of them. Not "3 件事", "29 号", "55%".
static TOPIC: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(concat!(
        r"(?m)^(?P<before>\s*)(?P<listed>\d{1,7}(?:(?:\s*[、,，和跟与]\s*|\s+)\d{1,7})*)(?P<after>\s*",
        r"(?:你|我|他|她|它|那|这|里|的|有|是|先|别|不|要|都|也|还|再|等|让|合|进|冲突|怎么|可以|能|能不能|已经|看|写|改|没问题|挺)[^\n]*)$",
    ))
});
/// More than the PRs it begins with.
static BEYOND: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(r"(?i)其[他它余]|别的|剩|全|所有|每|什么|一起|\b(?:others?|rest|all|every\w*|any\w*)\b")
});

/// `text` with a `#` before the numbers that a line begins with, where each is the number of one of `prs`.
/// As it is when it names a PR in another way, or speaks of more than these.
#[must_use]
pub fn with_sharp(text: &str, prs: &BTreeSet<String>) -> String {
    let own = own_lines(text);
    if !prs_by_number(&own).is_empty() || !urls(&own).is_empty() || matches(&BEYOND, &own) {
        return text.to_owned();
    }
    let is_pr = |n: &str| prs.iter().any(|u| u.rsplit('/').next() == Some(n));
    let digits = |c: char| !c.is_ascii_digit();
    all(&TOPIC).map_or_else(
        || text.to_owned(),
        |re| {
            let sharp = |hit: &regex::Captures<'_>| {
                let numbers = hit["listed"].split(digits).filter(|n| !n.is_empty());
                let numbers: Vec<&str> = numbers.collect();
                // "55 你解决吧，都先别合" is of all of them.
                let all = numbers.len() == 1 && hit["after"].contains('都');
                if all || !numbers.iter().all(|n| is_pr(n)) {
                    return hit[0].to_owned();
                }
                let named: Vec<String> = numbers.iter().map(|n| format!("#{n}")).collect();
                format!("{}{}{}", &hit["before"], named.join("、"), &hit["after"])
            };
            re.replace_all(text, sharp).into_owned()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::super::{is_plain_hold, undoes_green};
    use super::*;

    const PR: &str = "https://github.com/acme/app/pull/41";

    #[test]
    fn a_hold_is_of_the_pr_the_message_begins_with() {
        let known: BTreeSet<String> = [41, 55, 56]
            .map(|n| PR.replace("41", &n.to_string()))
            .into();
        let holds = |t: &str| {
            let t = with_sharp(t, &known);
            (is_plain_hold(&t, PR), undoes_green(&t, PR, true))
        };
        for t in ["55 你解决吧，先别合", "55 有冲突，先别合", "55 先别合"] {
            assert_eq!(holds(t), (false, false), "{t}");
        }
        for t in [
            "41 你解决吧，先别合",
            "先别合",
            "都先别合",
            "55 你解决吧，都先别合",
            "55 你解决吧，其他的先别合",
            "55 你解决吧，别的也先别合",
            // No PR of that number, or no number of a PR.
            "57 你解决吧，先别合",
            "55 件事没做完，先别合",
            "55 个人还没看，先别合",
            "55% 还没测，先别合",
            "先别合，55 你解决吧",
            "41 55 你解决吧，先别合",
        ] {
            assert_eq!(holds(t), (true, true), "{t}");
        }
    }
}

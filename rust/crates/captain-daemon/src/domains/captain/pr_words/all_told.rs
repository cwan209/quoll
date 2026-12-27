//! "都合了吧" when Quoll told of its PRs one after the other, each as it was done, while the person was
//! away: four were open, only the two of the newest message were merged, and a card asked about the
//! others (real Claude, 12/27).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::held::is_held;
use super::several::{HowMany, is_of_the_rest};
use super::{Action, Said, matches, quoted, regex, speaks_of_merging, urls};

/// Offers those it names, or counts them: "all" are these, not what else is open.
static OFFERS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r"(?i)[?？]|[两俩]|(?:[三四五六七八九十几]|\d)\s*个|这些|\b(?:both|two|three|these|those|either)\b",
    )
});

/// Whether `url` is one of those told of since the person last spoke of merging. Only Quoll's own PRs
/// count, and none when another one was named among them. A "not yet" without a number is about them too.
pub(super) fn is_told_of(how: HowMany, said: &Said<'_>, action: Action, url: &str) -> bool {
    if !matches!(how, HowMany::All) || action != Action::Merge || quoted(said.words).is_some() {
        return false;
    }
    let spoke = |t: &&str| said.mine.contains(t) && speaks_of_merging(t);
    let since: Vec<&str> = said
        .before
        .iter()
        .rev()
        .take_while(|t| !spoke(t))
        .copied()
        .collect();
    let mut quolls = since.iter().filter(|t| !said.mine.contains(t));
    let newest = quolls.find(|t| !urls(t).is_empty());
    if newest.is_none_or(|t| matches(&OFFERS, t)) {
        return false;
    }
    let named: BTreeSet<String> = since.iter().flat_map(|t| urls(t)).collect();
    is_of_the_rest(None, &named, said, url) && !is_held(HowMany::Rest(None), said, url)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::super::{Action, Said, refusal};

    fn site(n: u32) -> String {
        format!("https://github.com/acme/site/pull/{n}")
    }

    /// Which of #1 to #4 are merged for "都合了吧". Those in `mine` are the person's.
    fn merged(before: &[&str], mine: &[&str], not_own: Option<u32>) -> Vec<u32> {
        let every: BTreeSet<String> = (1..=4).map(site).collect();
        let said = Said {
            words: "都合了吧，有冲突就解掉",
            before: before.to_vec(),
            mine: mine.to_vec(),
            own: (every.iter())
                .filter(|u| not_own.is_none_or(|n| **u != site(n)))
                .cloned()
                .collect(),
            open: every,
            ..Said::default()
        };
        let given = |n: &u32| refusal(&said, Action::Merge, &site(*n), None).is_none();
        (1..=4).filter(given).collect()
    }

    #[test]
    fn all_are_those_told_of_one_by_one() {
        let done = |n: u32| format!("加了一块，测试和 CI 都通过，等你看过合并：{}", site(n));
        let last = format!("{}。和 {} 合并后再发布", done(4), site(3));
        let told = [done(1), done(2), done(3), last];
        let [one, two, three, four] = told.each_ref().map(String::as_str);
        let wish = "网站想加一个目录页";
        assert_eq!(
            merged(&[one, wish, two, three, four], &[wish], None),
            [1, 2, 3, 4]
        );
        // What was said of merging before was about what was there then.
        let before = "#1 合了吧";
        assert_eq!(
            merged(&[one, two, before, three, four], &[before], None),
            [3, 4]
        );
        // The newest offers two.
        let offer = format!("{} 和 {} 可以合了，合吗？", site(3), site(4));
        assert_eq!(merged(&[one, two, &offer], &[], None), [3, 4]);
        let both = format!("这两个等你看：{}、{}", site(3), site(4));
        assert_eq!(merged(&[one, two, &both], &[], None), [3, 4]);
        // A colleague's among them.
        assert_eq!(merged(&[one, two, three, four], &[], Some(2)), [3, 4]);
        let held = "#1 先放着";
        assert_eq!(
            merged(&[one, held, two, three, four], &[held], None),
            [2, 3, 4]
        );
        let wait = "先等等，我还没看";
        let some = merged(&[one, two, wait, three, four], &[wait], None);
        assert!(!some.contains(&1) || some == [1, 2, 3, 4], "{some:?}");
    }
}

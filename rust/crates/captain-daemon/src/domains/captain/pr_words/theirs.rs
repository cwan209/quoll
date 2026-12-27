//! "都合了吧" under a list of all open PRs, four of Quoll's own and one of a colleague's: the colleague's
//! was merged along (real Claude, 12/27). "All" there are Quoll's own; the other one needs its number,
//! the count of the list, or a question that asked for it.

use std::collections::BTreeSet;

use super::several::{asked_about, is_list};
use super::{Action, Said, urls};

/// The PRs whose company leaves the one at `url` out of "all": Quoll's own, when it is not.
pub(super) fn apart_from(said: &Said<'_>, action: Action, url: &str) -> BTreeSet<String> {
    let lasting = matches!(action, Action::Merge | Action::Close);
    if !lasting || said.own.contains(url) || was_asked(said, action, url) {
        return BTreeSet::new();
    }
    said.own.clone()
}

/// Whether the newest message with PRs is Quoll's question for all of them, this one too.
fn was_asked(said: &Said<'_>, action: Action, url: &str) -> bool {
    let newest = said.before.iter().rev().find(|t| !urls(t).is_empty());
    newest.is_some_and(|t| {
        !said.mine.contains(t) && is_list(t, action) && asked_about(t).contains(url)
    })
}

/// Why "all" does not plainly mean the PR.
pub(super) fn unclear(apart: &BTreeSet<String>) -> &'static str {
    if apart.is_empty() {
        "it is not clear which PRs the person means: those named last in the chat are not as many, or not this one"
    } else {
        "it is not clear that the person means this PR too: no task of yours made it, and \"all\" may be yours alone. Ask about this one by its number"
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Said, refusal};
    use std::collections::BTreeSet;

    const REPO: &str = "https://github.com/acme/bits/pull/";
    const LIST: &str = "| PR | 作者 |\n| [#1](https://github.com/acme/bits/pull/1) | Quoll |\n| [#2](https://github.com/acme/bits/pull/2) | Quoll |\n| [#5](https://github.com/acme/bits/pull/5) | Mara |";

    fn merged(chat: &str, own: &[u8], words: &str) -> Vec<u8> {
        let url = |n: u8| format!("{REPO}{n}");
        let of = |ns: &[u8]| ns.iter().map(|n| url(*n)).collect::<BTreeSet<_>>();
        let said = Said {
            words,
            before: vec!["现在还有哪些 PR 开着？列一下", chat],
            mine: vec!["现在还有哪些 PR 开着？列一下"],
            open: of(&[1, 2, 5]),
            own: of(own),
            alone: true,
            ..Said::default()
        };
        let ok = |n: &u8| refusal(&said, Action::Merge, &url(*n), None).is_none();
        [1, 2, 5].into_iter().filter(ok).collect()
    }

    #[test]
    fn all_of_a_list_are_quolls_own() {
        for words in [
            "都合了吧",
            "全部合并",
            "merge them all",
            "bits 的 PR 都合了吧",
        ] {
            assert_eq!(merged(LIST, &[1, 2], words), [1, 2], "{words}");
        }
    }

    #[test]
    fn a_colleagues_is_merged_when_it_is_meant() {
        for words in ["3 个都合了吧", "#1、#2、#5 都合了吧"] {
            assert_eq!(merged(LIST, &[1, 2], words), [1, 2, 5], "{words}");
        }
        // None is Quoll's own: these were listed, and are meant.
        assert_eq!(merged(LIST, &[], "都合了吧"), [1, 2, 5]);
        let asked = format!("{LIST}\n\n这 3 个 PR 都合并吗？");
        assert_eq!(merged(&asked, &[1, 2], "都合了吧"), [1, 2, 5]);
    }
}

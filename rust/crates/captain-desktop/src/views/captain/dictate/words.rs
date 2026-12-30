//! What speech needs of the tasks: the names that may be said, and the pull requests a spoken number
//! can mean. Platform-free.

use std::collections::HashSet;

use captain_voice::spoken;

use crate::store::model::Data;

/// Words of the trade that the model otherwise writes down as others that sound alike.
const TRADE: &[&str] = &[
    "Quoll", "PR", "daemon", "worktree", "merge", "rebase", "commit", "push", "branch", "main",
    "review", "CI", "repo", "Claude", "Codex", "token", "prompt", "plan", "task", "subtask",
    "worker", "leader", "bug", "API", "UI", "README",
];

/// More names than this made the model slower and no better (Mac mini, 12/30: tried with 43).
const MOST: usize = 60;

/// A title longer than this is a sentence, which nobody says word for word.
const LONGEST: usize = 40;

/// The names that may be said now: the trade's, the repositories, and the tasks touched last.
#[must_use]
pub fn names(d: &Data) -> Vec<String> {
    let mut nodes: Vec<_> = d.nodes.iter().filter(|n| n.archived_at.is_none()).collect();
    nodes.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let repos = nodes.iter().filter_map(|n| {
        let repo = n.repo.as_deref()?.trim_end_matches('/');
        repo.rsplit('/').next()
    });
    let titles = nodes.iter().map(|n| n.title.trim());
    let mut seen = HashSet::new();
    TRADE
        .iter()
        .copied()
        .chain(repos)
        .chain(titles)
        .filter(|n| !n.is_empty() && n.chars().count() <= LONGEST && seen.insert(*n))
        .take(MOST)
        .map(Into::into)
        .collect()
}

/// The pull request numbers in `text` that are none of `known`: misheard, or not Quoll's.
#[must_use]
pub fn strange_prs(text: &str, known: &[u32]) -> Vec<u32> {
    // With none known there is nothing to compare with.
    if known.is_empty() {
        return Vec::new();
    }
    let mut said = spoken::pr_numbers(text);
    said.retain(|n| !known.contains(n));
    said
}

/// `text` as it goes between what is there already: two English words are not run together.
#[must_use]
pub fn between(before: &str, text: &str, after: &str) -> String {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    // After an English full stop or comma too.
    let ends = before.chars().next_back();
    let left =
        (word(ends) || ends.is_some_and(|c| ".,!?;:)".contains(c))) && word(text.chars().next());
    let right = word(text.chars().next_back()) && word(after.chars().next());
    let space = |on: bool| if on { " " } else { "" };
    format!("{}{text}{}", space(left), space(right))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::Node;

    #[test]
    fn the_tasks_touched_last_come_first_and_sentences_stay_out() {
        let node = |title: &str, at: &str, repo: Option<&str>| Node {
            title: title.into(),
            updated_at: Some(at.into()),
            repo: repo.map(Into::into),
            ..Node::default()
        };
        let mut nodes = vec![
            node("Old", "2026-12-01", Some("/r/shop")),
            node("修登录", "2026-12-03", Some("/r/shop/")),
            node(&"长".repeat(41), "2026-12-04", None),
        ];
        nodes.push(Node {
            archived_at: Some("2026-12-02".into()),
            ..node("Gone", "2026-12-05", None)
        });
        let d = Data {
            nodes,
            ..Data::default()
        };
        let all = names(&d);
        assert_eq!(all[TRADE.len()..], ["shop", "修登录", "Old"]);
    }

    #[test]
    fn a_number_quoll_does_not_know_is_told() {
        let known = [2715, 12];
        assert_eq!(strange_prs("合并 PR 29715 和 PR 12", &known), [29_715]);
        assert!(strange_prs("合并 PR 29715", &[]).is_empty());
    }

    #[test]
    fn english_words_get_a_space_and_chinese_ones_none() {
        assert_eq!(between("fix", "the login", "page"), " the login ");
        assert_eq!(between("Done.", "Next", ""), " Next");
        assert_eq!(between("先看", "PR 12", "，"), "PR 12");
        assert_eq!(between("", "好", "的"), "好");
    }
}

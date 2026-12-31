//! Which finished or open tree the words of a new task speak of: its PR, its id, its title, its
//! ticket. "Make a walkthrough of #9812", said of a finished task's PR, became a tree of its own
//! (Luke, 12/31): the list of trees shows once in half an hour, and it had no PR numbers.

use std::collections::{BTreeSet, HashMap};

use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::domains::wiki::ArtifactListParams;
use captain_core::{CaptainMessageKind, Core, Origin, TaskCreateParams, TaskNode};
use captain_protocol::CaptainError;

use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{names, says_number};
use crate::domains::git::worktrees::tickets_in;
use crate::domains::subscriptions::pr_links::prs_in;
use crate::run_control::short_id;

/// An older message is not what the new task is about.
const SAID_MS: i64 = 30 * 60_000;
/// A shorter title is a word of many sentences ("Shop", "导出").
const TITLE: usize = 4;
pub(super) const TITLE_NAMED: &str = "its title";

/// What was said of the new task.
#[derive(Debug, Default)]
pub(super) struct Words {
    /// The person's newest message.
    said: String,
    /// When they said it.
    at: Option<i64>,
    /// Its title, brief and criteria.
    written: String,
}

impl Words {
    pub(super) fn of(c: &Core, p: &TaskCreateParams, now: i64) -> Result<Self, CaptainError> {
        let page = c.captain_history(&CaptainHistoryParams {
            cursor: None,
            limit: Some(100),
        })?;
        let mut items = page.items.into_iter();
        let last = items
            .rfind(|m| m.origin == Origin::User && m.kind == CaptainMessageKind::UserText)
            .filter(|m| ms_from_iso(&m.created_at).is_some_and(|at| now - at < SAID_MS));
        let parts = [Some(&p.title), p.brief.as_ref(), p.acceptance.as_ref()];
        let parts: Vec<&str> = parts.into_iter().flatten().map(String::as_str).collect();
        Ok(Self {
            at: last.as_ref().and_then(|m| ms_from_iso(&m.created_at)),
            said: last.map_or_else(String::new, |m| m.body),
            written: parts.join("\n"),
        })
    }

    /// The tasks whose PRs the new one is about: those its title names, else those the person
    /// named, else those in its brief. `known` has each PR with its task.
    pub(super) fn prs<'a>(&self, title: &str, known: &'a [(String, String)]) -> Vec<&'a str> {
        let all: BTreeSet<String> = known.iter().map(|(url, _)| url.clone()).collect();
        let of = |words: &str, bare: bool| {
            let named = known.iter().filter(|(url, _)| {
                names(words, url, &all)
                    || bare && (says_number(words, url) || has_number(words, url))
            });
            named.map(|(_, id)| id.as_str()).collect::<Vec<_>>()
        };
        [(title, true), (&self.said, true), (&self.written, false)]
            .into_iter()
            .map(|(words, bare)| of(words, bare))
            .find(|n| !n.is_empty())
            .unwrap_or_default()
    }

    /// What in the words names the tree of `root`, whose tasks are `ids` and PRs `prs`.
    pub(super) fn name(&self, root: &TaskNode, ids: &[&str], prs: &[String]) -> Option<String> {
        // Made since they spoke, so for this very message: the first of two tasks has its title from
        // the words that ask for the second.
        let made = ms_from_iso(&root.task.created_at);
        if self.at.zip(made).is_some_and(|(said, made)| made > said) {
            return None;
        }
        let known: BTreeSet<String> = prs.iter().cloned().collect();
        let both = [self.said.as_str(), self.written.as_str()];
        for url in prs {
            if both.iter().any(|w| names(w, url, &known)) || says_number(&self.said, url) {
                return Some(format!("its PR {}", number(url)));
            }
        }
        if let Some(id) = ids.iter().find(|id| {
            let short = short_id(id);
            both.iter().any(|w| w.contains(**id) || w.contains(&short))
        }) {
            return Some(format!("its task {}", short_id(id)));
        }
        let about = format!("{}\n{}", root.task.title, root.task.brief);
        let its = tickets_in(&about);
        let ticket = both.iter().flat_map(|w| tickets_in(w));
        if let Some(t) = ticket.into_iter().find(|t| its.contains(t)) {
            return Some(format!("its ticket {t}"));
        }
        let title = root.task.title.trim().to_lowercase();
        if title.chars().count() >= TITLE && both.iter().any(|w| w.to_lowercase().contains(&title))
        {
            return Some(TITLE_NAMED.to_owned());
        }
        None
    }
}

/// Whether a long number of a PR stands in `text` by itself, whatever follows it: "Draw 9811 three
/// ways". Only for the PRs of one tree: a shorter one counts things as well.
fn has_number(text: &str, url: &str) -> bool {
    let number = url.rsplit('/').next().unwrap_or_default();
    let mut words = text.split(|c: char| !(c.is_ascii_alphanumeric() || "_.:%$/-".contains(c)));
    number.len() >= 3 && words.any(|w| w.trim_end_matches(['.', ':']) == number)
}

/// `#41` of a PR's address.
fn number(url: &str) -> String {
    format!("#{}", url.rsplit('/').next().unwrap_or_default())
}

/// The addresses of the PRs in each tree, by its top-level task, the oldest first.
#[allow(clippy::implicit_hasher)]
pub fn prs_of_trees(
    c: &Core,
    nodes: &HashMap<String, TaskNode>,
) -> Result<HashMap<String, Vec<String>>, CaptainError> {
    let all = c.artifact_list(&ArtifactListParams {
        kind: Some("pr".into()),
        ..ArtifactListParams::default()
    })?;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for a in &all {
        let Some(root) = root_of(nodes, &a.task_id) else {
            continue;
        };
        let its = out.entry(root.to_owned()).or_default();
        for (_, url) in prs_in(&a.ref_) {
            if !its.contains(&url) {
                its.push(url);
            }
        }
    }
    Ok(out)
}

/// The top-level task above `id`.
pub(super) fn root_of<'a>(nodes: &'a HashMap<String, TaskNode>, id: &str) -> Option<&'a str> {
    let mut at = nodes.get(id)?;
    // A tree is never this deep; a broken one must not keep Quoll here.
    for _ in 0..64 {
        match at.task.parent_id.as_ref().and_then(|p| nodes.get(p)) {
            Some(above) => at = above,
            None => return Some(&at.task.id),
        }
    }
    None
}

/// ` PR #41, #43`, the newest ones, or nothing.
#[must_use]
pub fn pr_note(prs: Option<&Vec<String>>) -> String {
    const MOST: usize = 5;
    let prs = prs.map_or(&[][..], Vec::as_slice);
    if prs.is_empty() {
        return String::new();
    }
    let last = &prs[prs.len().saturating_sub(MOST)..];
    let numbers: Vec<String> = last.iter().map(|u| number(u)).collect();
    format!(", PR {}", numbers.join(", "))
}

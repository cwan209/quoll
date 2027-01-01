//! Which PRs and tasks the words of a new task speak of. "Make a walkthrough of #9812", said of a
//! finished task's PR, became a tree of its own (Luke, 12/31).

use std::collections::{BTreeSet, HashMap};

use captain_core::domains::captain::CaptainHistoryParams;
use captain_core::domains::wiki::ArtifactListParams;
use captain_core::{CaptainMessageKind, Core, Origin, TaskCreateParams, TaskNode};
use captain_protocol::CaptainError;

use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{names, says_number};
use crate::domains::subscriptions::pr_links::prs_in;
use crate::run_control::short_id;

/// An older message is not what the new task is about.
const SAID_MS: i64 = 30 * 60_000;

/// What was said of the new task.
#[derive(Debug, Default)]
pub(super) struct Words {
    /// The person's newest message.
    said: String,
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
}

/// What in the title of a new task names a tree, whose tasks are `ids` and PRs `prs`.
pub(super) fn in_title(title: &str, ids: &[&str], prs: &[String]) -> Option<String> {
    let known: BTreeSet<String> = prs.iter().cloned().collect();
    let pr = |url: &&String| {
        names(title, url, &known) || says_number(title, url) || has_number(title, url)
    };
    if let Some(url) = prs.iter().find(pr) {
        return Some(format!("its PR {}", number(url)));
    }
    let id = |id: &&&str| title.contains(**id) || title.contains(&short_id(id));
    ids.iter()
        .find(id)
        .map(|i| format!("its task {}", short_id(i)))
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

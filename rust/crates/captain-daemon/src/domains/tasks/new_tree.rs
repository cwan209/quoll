//! Captain opened a new top-level task for work that continued a tree it already had (Luke 12/23).
//! Its instructions say to look first. A new one whose own title names a PR or a task of a tree, or
//! is the title of one, is refused once; the same command again goes through.
//! Until 1/1 each new tree was asked about, with the list, and each one where the person's words
//! named another. In no refusal we have on record with real Claude (12/29 to 1/1) did that change
//! where the work went, and the person waited 4 to 10 s each time. What puts work in its place is the list with its PR numbers
//! that Captain has anyway, and `its_step.rs`.
//! Only Captain: the person's own tasks go where they put them, leaders cannot make trees.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Mutex, PoisonError};

use captain_core::{DisplayState, TaskCreateParams, TaskNode};
use captain_protocol::{CaptainError, ErrorCode, Role};

use super::Tasks;
use super::named_tree::{in_title, pr_note, prs_of_trees, root_of};
use crate::clock::ms_from_iso;
use crate::domain::Call;
use crate::domains::captain::digest::{goal_line, recently_finished};
use crate::run_control::short_id;

/// Trees in one refusal, the last changed first.
const MAX_TREES: usize = 10;
/// Subtask titles per tree.
const MAX_KIDS: usize = 8;
/// A command repeated later than this is asked about again: other trees may be there by then.
const ASKED_MS: i64 = 30 * 60_000;

/// Titles of top-level tasks Captain was asked about, and when.
#[derive(Debug, Default)]
pub(super) struct Asked(Mutex<HashMap<String, i64>>);

impl Asked {
    /// Whether this title was asked about just now. That uses it up: the next task of that name is
    /// new work again.
    fn take(&self, title: &str, now: i64) -> bool {
        let mut m = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        m.retain(|_, at| now - *at < ASKED_MS);
        m.remove(title).is_some()
    }

    fn put(&self, title: &str, now: i64) {
        let mut m = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        m.insert(title.to_owned(), now);
    }
}

/// Where a tree's work happens. `Unknown`: no repository settled yet, so it may be any of them.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    NoRepo,
    Repo(String),
    Unknown,
}

impl Place {
    fn may_be(&self, other: &Self) -> bool {
        self == other || *self == Self::Unknown || *other == Self::Unknown
    }
}

/// The PRs of each tree, by its top-level task.
type Prs = HashMap<String, Vec<String>>;

/// One tree as the refusal shows it.
fn row(n: &TaskNode, nodes: &HashMap<String, TaskNode>, prs: &Prs) -> String {
    let mut out = format!(
        "\n- {} \"{}\" ({}{})",
        short_id(&n.task.id),
        n.task.title,
        n.display_state,
        pr_note(prs.get(&n.task.id))
    );
    if let Some(goal) = goal_line(&n.task.brief) {
        let _ = write!(out, ": {goal}");
    }
    let mut kids: Vec<&TaskNode> = nodes
        .values()
        .filter(|k| {
            k.task.parent_id.as_deref() == Some(n.task.id.as_str()) && k.task.archived_at.is_none()
        })
        .collect();
    kids.sort_by(|a, b| a.task.ord.total_cmp(&b.task.ord));
    if !kids.is_empty() {
        let titles: Vec<&str> = kids
            .iter()
            .take(MAX_KIDS)
            .map(|k| k.task.title.as_str())
            .collect();
        let more = match kids.len().saturating_sub(MAX_KIDS) {
            0 => String::new(),
            m => format!(" and {m} more"),
        };
        let _ = write!(out, " Subtasks: {}{more}.", titles.join("; "));
    }
    out
}

/// The `trees` that `title` names, each with what names it.
fn named<'a>(
    title: &str,
    trees: &[&'a TaskNode],
    nodes: &HashMap<String, TaskNode>,
    prs: &Prs,
) -> Vec<(&'a TaskNode, String)> {
    let mut ids: HashMap<&str, Vec<&str>> = HashMap::new();
    for id in nodes.keys() {
        if let Some(root) = root_of(nodes, id) {
            ids.entry(root).or_default().push(id);
        }
    }
    let of = |n: &TaskNode| {
        let ids = ids.get(n.task.id.as_str()).map_or(&[][..], Vec::as_slice);
        if n.task.title == title {
            return Some("its title".to_owned());
        }
        in_title(
            title,
            ids,
            prs.get(&n.task.id).map_or(&[][..], Vec::as_slice),
        )
    };
    trees.iter().filter_map(|n| Some((*n, of(n)?))).collect()
}

/// `named`: each tree with what names it.
fn refusal(
    title: &str,
    named: &[(&TaskNode, String)],
    nodes: &HashMap<String, TaskNode>,
    prs: &Prs,
) -> CaptainError {
    let mut rows = String::new();
    for (n, why) in named.iter().take(MAX_TREES) {
        let _ = write!(rows, "{} (named: {why})", row(n, nodes, prs));
    }
    let id = named.first().map_or("<id>", |(n, _)| n.task.id.as_str());
    CaptainError::new(
        ErrorCode::Validation,
        format!(
            "not created yet: \"{title}\" would be a new tree, but it names one that is there:{rows}"
        ),
    )
    .with_hint(format!(
        "a change to what it made, a review, a walkthrough or a document about it, an answer to a comment on its PR: all go under it, also when it is finished: `capi task new '<title>' --parent {id} --phase approved …`, or the way your task-sizing skill says for its state. Only when this is another matter, or is to wait until its PR is merged, run the same command again: it goes through",
    ))
}

impl Tasks {
    async fn place(&self, repo: Option<&str>, no_repo: bool) -> Place {
        if no_repo {
            return Place::NoRepo;
        }
        match self.worktrees.resolve_repo(repo).await {
            Ok(top) => Place::Repo(top),
            Err(_) => Place::Unknown,
        }
    }

    /// Refuses Captain's new top-level task once when its title names a tree.
    pub(super) async fn ask_which_tree(
        &self,
        p: &TaskCreateParams,
        call: &Call,
    ) -> Result<(), CaptainError> {
        if call.caller.kind != Role::Captain || p.parent_id.is_some() || call.opts.dry_run {
            return Ok(());
        }
        let now = self.rt.clock.now_ms();
        if self.asked.take(&p.title, now) {
            return Ok(());
        }
        let nodes = self.store.query(captain_core::Core::task_nodes)?;
        let mut open: Vec<&TaskNode> = nodes
            .values()
            .filter(|n| n.task.parent_id.is_none())
            .filter(|n| match n.display_state {
                DisplayState::Cancelled | DisplayState::Archived => false,
                DisplayState::Done => recently_finished(n, now),
                _ => true,
            })
            .collect();
        open.sort_by_key(|n| std::cmp::Reverse(ms_from_iso(&n.task.updated_at)));
        let here = self.place(p.repo.as_deref(), p.no_repo == Some(true)).await;
        let mut trees = Vec::new();
        // One look per repository, however many trees it has.
        let mut seen: Vec<((Option<&str>, bool), Place)> = Vec::new();
        for n in open {
            let key = (n.task.repo.as_deref(), n.task.no_repo);
            let known = seen
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, at)| at.clone());
            let there = if let Some(at) = known {
                at
            } else {
                let at = self.place(key.0, key.1).await;
                seen.push((key, at.clone()));
                at
            };
            if here.may_be(&there) {
                trees.push(n);
            }
        }
        let made = self.made_by_tasks(p, now).await?;
        let (named, prs) = self.store.query(|c| {
            let mut prs = prs_of_trees(c, &nodes)?;
            for (url, id) in &made {
                if let Some(root) = root_of(&nodes, id) {
                    let its = prs.entry(root.to_owned()).or_default();
                    if !its.contains(url) {
                        its.push(url.clone());
                    }
                }
            }
            Ok((named(&p.title, &trees, &nodes, &prs), prs))
        })?;
        if named.is_empty() {
            return Ok(());
        }
        self.asked.put(&p.title, now);
        Err(refusal(&p.title, &named, &nodes, &prs))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::testkit::{Harness, init_repo, set_intent};
    use captain_core::{RunRole, TaskIntent};

    async fn captain(h: &Harness, p: Value) -> Result<Value, captain_protocol::ErrorBody> {
        let c = h.agent(RunRole::Captain, None);
        h.call_as(&c, "task.create", p, crate::domain::CallOptions::default())
            .await
    }

    async fn tree(h: &Harness, p: Value) -> String {
        h.ok("task.create", p).await["task"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// Luke, 12/31: a walkthrough of a finished task's PR became a task of its own.
    #[tokio::test]
    async fn a_tree_that_the_title_names_is_asked_about_each_time() {
        let h = Harness::new(true).await;
        let done = tree(
            &h,
            json!({"title": "Export notes", "brief": "Write CSV files."}),
        )
        .await;
        tree(&h, json!({"title": "Quote commas", "parentId": done})).await;
        let pr = "https://github.com/acme/notes/pull/9811";
        h.ok(
            "artifact.add",
            json!({"taskId": done, "kind": "pr", "ref": pr}),
        )
        .await;
        set_intent(&h.store, &done, TaskIntent::Done);
        tree(&h, json!({"title": "Search notes"})).await;
        for (title, why) in [
            ("Walkthrough of #9811", "its PR #9811"),
            ("Draw 9811 three ways", "its PR #9811"),
            (&format!("Explain {done}"), "its task t_"),
            ("Export notes", "its title"),
        ] {
            let e = captain(&h, json!({"title": title})).await.unwrap_err();
            for part in [why, "Write CSV files.", "Subtasks: Quote commas."] {
                assert!(e.message.contains(part), "{title}: {}", e.message);
            }
            assert!(!e.message.contains("Search notes"), "{}", e.message);
            let hint = e.hint.unwrap();
            assert!(hint.contains(&format!("--parent {done}")), "{hint}");
            // It is another matter after all, and that answer is good for one task.
            captain(&h, json!({"title": title})).await.unwrap();
            assert!(captain(&h, json!({"title": title})).await.is_err());
            h.rt.clock.advance(ASKED_MS);
            assert!(captain(&h, json!({"title": title})).await.is_err());
        }
        // Under a tree: no question. Nor does anybody ask the person.
        let under = json!({"title": "Look at #9811", "parentId": done});
        captain(&h, under).await.unwrap();
        tree(&h, json!({"title": "Look at #9811"})).await;
    }

    /// Real Claude, 1/1: refused three times of three, and the same command again each time.
    #[tokio::test]
    async fn new_work_is_made_at_once() {
        let h = Harness::new(true).await;
        let done = tree(&h, json!({"title": "Export notes"})).await;
        let pr = "https://github.com/acme/notes/pull/41";
        h.ok(
            "artifact.add",
            json!({"taskId": done, "kind": "pr", "ref": pr}),
        )
        .await;
        for p in [
            json!({"title": "Dark mode"}),
            json!({"title": "Check the version", "brief": "They looked at #41: fine."}),
            json!({"title": "41 more tests"}),
            json!({"title": "Conflict of #57"}),
            json!({"title": "Export notes as PDF"}),
        ] {
            captain(&h, p).await.unwrap();
        }
    }

    #[tokio::test]
    async fn archived_cancelled_and_other_places_do_not_count() {
        let h = Harness::new(true).await;
        init_repo(&h.ws.join("other"));
        let gone = tree(&h, json!({"title": "Dropped"})).await;
        set_intent(&h.store, &gone, TaskIntent::Cancelled);
        let old = tree(&h, json!({"title": "Shelved"})).await;
        h.ok("task.archive", json!({"id": old})).await;
        tree(&h, json!({"title": "Elsewhere", "repo": "other"})).await;
        tree(&h, json!({"title": "Research", "noRepo": true})).await;
        for title in ["Dropped", "Shelved", "Elsewhere", "Research"] {
            captain(&h, json!({"title": title})).await.unwrap();
        }
    }
}

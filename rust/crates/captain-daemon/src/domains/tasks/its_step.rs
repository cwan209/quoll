//! Work on a PR goes under the step that opened it. Quoll put a walkthrough, a drawing, a restack and
//! the conflicts of two PRs beside the steps of the plan, though both PRs came out of one of them:
//! "Quoll should have known which step this belongs to" (Luke, 12/31). It does: a PR is on record
//! with the task that opened it. So this is no question to an agent, and no refusal.

use std::collections::HashMap;

use captain_core::domains::wiki::{Artifact, ArtifactListParams};
use captain_core::{Core, TaskCreateParams, TaskIntent, TaskNode, TaskPhase};
use captain_protocol::{CaptainError, Role};

use super::Tasks;
use super::named_tree::Words;
use crate::domain::Call;
use crate::domains::sources::pr_checks::{all_open, last_seen};
use crate::domains::subscriptions::pr_links::{is_put_there, prs_in, task_of_branch};

/// The tasks from `id` up to the top, itself first.
fn upwards<'a>(nodes: &'a HashMap<String, TaskNode>, id: &str) -> Vec<&'a TaskNode> {
    let mut out: Vec<&TaskNode> = Vec::new();
    let mut at = nodes.get(id);
    // A tree is never this deep; a broken one must not keep Quoll here.
    while let Some(n) = at.filter(|_| out.len() < 64) {
        out.push(n);
        at = n.task.parent_id.as_ref().and_then(|p| nodes.get(p));
    }
    out
}

/// Each PR under `top` with the task that opened it, the first one to have it on record, then those
/// `made` of branches that a task left. One that was only put somewhere (`task.attachPr`) counts
/// where nothing else is known.
fn steps(
    c: &Core,
    nodes: &HashMap<String, TaskNode>,
    top: &str,
    made: &[(String, String)],
) -> Result<Vec<(String, String)>, CaptainError> {
    let mut all = c.artifact_list(&ArtifactListParams {
        kind: Some("pr".into()),
        ..ArtifactListParams::default()
    })?;
    all.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    let (put, own): (Vec<_>, Vec<_>) = all.iter().partition(|a| is_put_there(a));
    let of = |a: &&Artifact| {
        let urls = prs_in(&a.ref_).into_iter();
        urls.map(|(_, url)| (url, a.task_id.clone()))
            .collect::<Vec<_>>()
    };
    let known = own.iter().flat_map(of).chain(made.iter().cloned());
    let mut out: Vec<(String, String)> = Vec::new();
    for (url, id) in known.chain(put.iter().flat_map(of)) {
        let is_below = upwards(nodes, &id).iter().any(|n| n.task.id == top);
        if is_below && !out.iter().any(|(u, _)| *u == url) {
            out.push((url, id));
        }
    }
    Ok(out)
}

/// The step below `top` with no worker of its own at it that all of `of` are in, or the lowest one above them.
fn shared<'a>(
    nodes: &'a HashMap<String, TaskNode>,
    top: &str,
    of: &[&str],
) -> Option<&'a TaskNode> {
    let (first, rest) = of.split_first()?;
    let rest: Vec<Vec<&TaskNode>> = rest.iter().map(|id| upwards(nodes, id)).collect();
    let is_step = |n: &TaskNode| {
        let t = &n.task;
        let free =
            t.intent == TaskIntent::Done || n.child_count > 0 && t.intent != TaskIntent::Cancelled;
        free && t.phase == TaskPhase::Approved && t.archived_at.is_none()
    };
    upwards(nodes, first)
        .into_iter()
        .take_while(|n| n.task.id != top)
        .find(|n| {
            rest.iter()
                .all(|r| r.iter().any(|m| m.task.id == n.task.id))
        })
        .filter(|n| is_step(n))
}

impl Tasks {
    /// The open PRs that the words of `p` name and that no task has on record as its own, each with the
    /// task that made its branch: the person opened it themselves.
    pub(super) async fn made_by_tasks(
        &self,
        p: &TaskCreateParams,
        now: i64,
    ) -> Result<Vec<(String, String)>, CaptainError> {
        let named = self.store.query(|c| {
            let own = c.artifact_list(&ArtifactListParams {
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })?;
            let own = own.iter().filter(|a| !is_put_there(a));
            let own: Vec<String> = own.flat_map(|a| prs_in(&a.ref_)).map(|(_, u)| u).collect();
            let open = all_open(c)?.into_iter().filter(|u| !own.contains(u));
            let open: Vec<(String, String)> = open.map(|u| (u.clone(), u)).collect();
            let urls = Words::of(c, p, now)?.prs(&p.title, &open);
            let mut out = Vec::new();
            for url in urls {
                for (key, _) in prs_in(url) {
                    if let Some(seen) = last_seen(c, &key)? {
                        // Its own branch: seen a moment ago, the PR is not on record with it yet.
                        let own = task_of_branch(c, &seen.head_ref)?;
                        out.push((url.to_owned(), own, seen));
                    }
                }
            }
            Ok(out)
        })?;
        let mut out = Vec::new();
        for (url, own, seen) in named {
            let of = match own {
                Some(id) => Some(id),
                None => {
                    let (branch, sha) = (&seen.head_ref, &seen.head_sha);
                    self.worktrees.maker_of_branch(branch, sha).await?
                }
            };
            out.extend(of.map(|id| (url, id)));
        }
        Ok(out)
    }

    /// Moves Captain's new task from the task it names down to the step whose PR it is about. Not
    /// under one whose worker is still at it: that one would lose its place (`split.rs`).
    pub(super) async fn to_its_step(
        &self,
        p: &mut TaskCreateParams,
        call: &Call,
    ) -> Result<(), CaptainError> {
        let (Role::Captain, Some(top)) = (call.caller.kind, &p.parent_id) else {
            return Ok(());
        };
        let now = self.rt.clock.now_ms();
        let made = self.made_by_tasks(p, now).await?;
        let step = self.store.query(|c| {
            let top = c.task_get(top)?.task.task.id;
            let nodes = c.task_nodes_around(&[&top])?;
            let steps = steps(c, &nodes, &top, &made)?;
            let named = Words::of(c, p, now)?.prs(&p.title, &steps);
            Ok(shared(&nodes, &top, &named).map(|n| n.task.id.clone()))
        })?;
        if let Some(step) = step {
            tracing::info!(
                title = p.title,
                step,
                "a task about a PR goes under its step"
            );
            p.parent_id = Some(step);
            // A place among the steps, where it is not any more.
            p.before = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::domain::CallOptions;
    use crate::testkit::{Harness, set_intent};
    use captain_core::{RunRole, TaskIntent};

    /// The tree of Luke's photo: five steps, then "Split into two PRs", which opened both.
    async fn refactor(h: &Harness) -> (String, String, String) {
        let new = async |p: Value| {
            let t = h.ok("task.create", p).await;
            t["task"]["id"].as_str().unwrap().to_owned()
        };
        let root = new(json!({"title": "Refactor store.go"})).await;
        let first = new(json!({"title": "Decompose", "parentId": root})).await;
        let split = new(json!({"title": "Split into two PRs", "parentId": root})).await;
        for n in [9811, 9812] {
            let url = format!("https://github.com/acme/app/pull/{n}");
            let pr = json!({"taskId": split, "kind": "pr", "ref": url});
            h.ok("artifact.add", pr).await;
        }
        let pr =
            json!({"taskId": first, "kind": "pr", "ref": "https://github.com/acme/app/pull/9700"});
        h.ok("artifact.add", pr).await;
        for id in [&first, &split, &root] {
            set_intent(&h.store, id, TaskIntent::Done);
        }
        (root, first, split)
    }

    async fn parent(h: &Harness, p: Value) -> String {
        let c = h.agent(RunRole::Captain, None);
        let out = h.call_as(&c, "task.create", p, CallOptions::default());
        let out = out.await.unwrap();
        out["task"]["parentId"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn what_is_about_a_pr_goes_under_the_step_that_opened_it() {
        let h = Harness::new(true).await;
        let (root, first, split) = refactor(&h).await;
        for title in [
            "Video walkthrough of 9811",
            "Draw 9811 three ways",
            "Restack #9812",
            "Resolve 9811 conflicts",
            "Compare #9811 and #9812",
        ] {
            let p = json!({"title": title, "parentId": root, "phase": "approved"});
            // The second one finds the step opened again by the first.
            assert_eq!(parent(&h, p).await, split, "{title}");
        }
        let p = json!({"title": "Fix the name", "brief": "From #9700.", "parentId": root});
        assert_eq!(parent(&h, p).await, first);
        // Of two steps, of none, or named by the person as another place.
        for title in ["Compare #9700 and #9811", "Rename the flags", "Read #9999"] {
            let p = json!({"title": title, "parentId": root});
            assert_eq!(parent(&h, p).await, root, "{title}");
        }
        let p = json!({"title": "Restack #9812", "parentId": first});
        assert_eq!(parent(&h, p).await, first);
    }

    #[tokio::test]
    async fn a_step_at_work_is_left_alone_and_so_is_what_the_person_makes() {
        let h = Harness::new(true).await;
        let (root, _, split) = refactor(&h).await;
        let p = json!({"title": "Restack #9812", "parentId": root});
        let mine = h.ok("task.create", p.clone()).await;
        assert_eq!(mine["task"]["parentId"], json!(root));
        set_intent(&h.store, &split, TaskIntent::Todo);
        assert_eq!(parent(&h, p).await, root);
    }
}

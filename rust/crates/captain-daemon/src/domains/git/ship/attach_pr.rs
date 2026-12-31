//! `task.attachPr` (1.110): a PR that is there already is shown with a task. The person had pushed one
//! of a task's two PRs themselves, and Quoll answered that it had no way to put it there (Luke, 12/31).
//! It is recorded under who asked, never as `system`: it is not the task's own work
//! (`pr_links::is_put_there`), so it neither ships, ends nor merges anything.

use std::path::Path;

use captain_core::domains::wiki::{Artifact, ArtifactAddParams, ArtifactListParams};
use captain_core::{Core, Task};
use captain_protocol::CaptainError;
use serde::{Deserialize, Serialize};

use super::open_pr::refuse;
use super::{ShipTrees, gh_read};
use crate::domain::Call;
use crate::domains::git::cmd::GhOptions;
use crate::domains::subscriptions::pr_links::{is_put_there, prs_in};
use crate::run_control::short_id;

#[derive(Debug, Deserialize)]
pub struct Params {
    pub id: String,
    pub pr: String,
    #[serde(default)]
    pub off: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub task_id: String,
    pub url: String,
    pub title: Option<String>,
    pub changed: bool,
}

/// What the caller named: a PR by its address, or by its number in the task's repository.
#[derive(Debug, PartialEq, Eq)]
enum Which {
    Url { key: String, url: String },
    Number(String),
}

impl Which {
    fn of(text: &str) -> Option<Self> {
        if let Some((key, url)) = prs_in(text).into_iter().next() {
            return Some(Self::Url { key, url });
        }
        let number = text.trim().trim_start_matches('#');
        let is_one = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
        is_one.then(|| Self::Number(number.to_owned()))
    }

    fn is(&self, a: &Artifact) -> bool {
        prs_in(&a.ref_).iter().any(|(key, _)| match self {
            Self::Url { key: named, .. } => key.eq_ignore_ascii_case(named),
            Self::Number(n) => key.rsplit_once('#').is_some_and(|(_, k)| k == n),
        })
    }
}

fn prs_on(c: &Core, task: &str) -> Result<Vec<Artifact>, CaptainError> {
    c.artifact_list(&ArtifactListParams {
        task_id: Some(task.to_owned()),
        kind: Some("pr".into()),
        ..ArtifactListParams::default()
    })
}

impl ShipTrees {
    pub(super) async fn attach_pr(&self, call: &Call, p: &Params) -> Result<Outcome, CaptainError> {
        let task = self.store.query(|c| c.task_get(&p.id))?.task.task;
        let Some(which) = Which::of(&p.pr) else {
            return Err(refuse(
                format!("{} names no PR", p.pr),
                "give its URL, https://github.com/<owner>/<repo>/pull/<number>, or its number",
            ));
        };
        if p.off {
            return self.take_off(call, &task, &which);
        }
        if task.archived_at.is_some() {
            return Err(refuse(
                format!("{} is archived", short_id(&task.id)),
                "`capi task unarchive` brings it back first",
            ));
        }
        let (key, url, title) = self.on_github(&task, &which).await?;
        let there = self.store.query(|c| prs_on(c, &task.id))?;
        let named = Which::Url {
            key,
            url: url.clone(),
        };
        let changed = !there.iter().any(|a| named.is(a));
        if changed {
            let add = ArtifactAddParams {
                task_id: task.id.clone(),
                kind: "pr".into(),
                ref_: url.clone(),
                title: Some(title.chars().take(200).collect()),
                state: None,
            };
            self.store
                .command(call, |c, ctx| c.artifact_add(ctx, &add))?;
        }
        Ok(Outcome {
            task_id: task.id,
            url,
            title: Some(title),
            changed,
        })
    }

    fn take_off(&self, call: &Call, task: &Task, which: &Which) -> Result<Outcome, CaptainError> {
        let mut there = self.store.query(|c| prs_on(c, &task.id))?;
        there.retain(|a| which.is(a));
        let Some(a) = there.iter().find(|a| is_put_there(a)) else {
            let id = short_id(&task.id);
            return Err(if there.is_empty() {
                refuse(
                    format!("that PR is not on {id}"),
                    "`capi task prs <id>` lists those of the task and of what is under it, each with its task",
                )
            } else {
                refuse(
                    format!("that PR has the work of {id}: it stays there"),
                    "only a PR that was put on a task by hand comes off again",
                )
            });
        };
        self.store
            .command(call, |c, ctx| c.artifact_remove(ctx, &a.id))?;
        Ok(Outcome {
            task_id: task.id.clone(),
            url: a.ref_.clone(),
            title: a.title.clone(),
            changed: true,
        })
    }

    /// The PR as GitHub has it: a wrong number is refused here, not shown as a dead link.
    async fn on_github(
        &self,
        task: &Task,
        which: &Which,
    ) -> Result<(String, String, String), CaptainError> {
        #[derive(Deserialize)]
        struct Seen {
            url: String,
            title: String,
        }
        let rec = self.store.query(|c| c.worktree_for_task(&task.id))?;
        let repo = match rec.map(|r| r.repo).filter(|r| Path::new(r).is_dir()) {
            Some(repo) => Some(repo),
            None if task.no_repo => None,
            None => (self.worktrees.resolve_repo(task.repo.as_deref()).await).ok(),
        };
        let named = match which {
            Which::Url { url, .. } => url,
            Which::Number(_) if repo.is_none() => {
                return Err(refuse(
                    format!("{} works in no repository", short_id(&task.id)),
                    "give the PR's URL instead of its number",
                ));
            }
            Which::Number(n) => n,
        };
        let gh = match &repo {
            Some(repo) => self.gh(Path::new(repo)).await,
            None => GhOptions::default(),
        };
        let args = ["pr", "view", named, "--json", "url,title"];
        let seen = gh_read::about_named(&args, &gh).await.map_err(|e| {
            let none = [
                "Could not resolve to a PullRequest",
                "no pull requests found",
            ];
            if none.iter().any(|n| e.body.message.contains(n)) {
                refuse(
                    format!("GitHub has no PR {named}"),
                    "ask the person which one they mean; one in another repository goes by its URL",
                )
            } else {
                e
            }
        })?;
        let seen: Option<Seen> = serde_json::from_str(&seen).ok();
        seen.and_then(|s| {
            let (key, url) = prs_in(&s.url).into_iter().next()?;
            Some((key, url, s.title))
        })
        .ok_or_else(|| {
            refuse(
                "GitHub's answer could not be read",
                "run it again in a minute",
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pr_is_named_by_its_address_or_its_number() {
        let number = |n: &str| Some(Which::Number(n.into()));
        assert_eq!(Which::of("9811"), number("9811"));
        assert_eq!(Which::of(" #9811"), number("9811"));
        assert_eq!(
            Which::of("https://github.com/acme/app/pull/9811/files"),
            Some(Which::Url {
                key: "acme/app#9811".into(),
                url: "https://github.com/acme/app/pull/9811".into(),
            })
        );
        for no in [
            "",
            "#",
            "the login one",
            "98a",
            "https://github.com/acme/app",
        ] {
            assert_eq!(Which::of(no), None, "{no}");
        }
    }
}

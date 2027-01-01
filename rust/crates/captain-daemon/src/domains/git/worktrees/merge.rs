//! Merging finished subtasks into their parent's branch (§19.3).

use std::path::Path;
use std::sync::PoisonError;

use captain_core::domains::tasks::lands_alone;
use captain_core::domains::worktrees::MergedParams;
use captain_core::{TaskIntent, WorktreeRecord};
use captain_protocol::CaptainError;

use super::both_added::attributes;
use super::merge_subject::{merge_of, merged_branch};
use super::pin::refs;
use super::{MergeProblem, OnBranch, Worktrees, lock_for};
use crate::domain::BoxFuture;
use crate::domains::git::hiccup;
use crate::domains::git::land::has_no_origin;
use crate::domains::git::line_ends;

/// What a tree's branch met when it was brought up to date (`catch_up`).
#[derive(Debug, PartialEq, Eq)]
pub enum CatchUp {
    /// The default branch, now in the task's branch.
    Merged(String),
    /// The default branch and the files in conflict: the merge was undone.
    Conflicts(String, Vec<String>),
    /// The default branch and which names are one file on this disk (`one_name.rs`): not merged.
    OneName(String, String),
}

/// The files in conflict, and git's output.
pub(super) type Conflict = (Vec<String>, String);

impl Worktrees {
    /// A tree's branch gets what landed on the default branch since it was cut: before it lands,
    /// and when it is reopened. Only where the tree lands by fast-forward (no PR host,
    /// `land.rs`), which would be refused otherwise. `None`: nothing to do.
    pub async fn catch_up(&self, task_id: &str) -> Result<Option<CatchUp>, CaptainError> {
        let rec = self.store().query(|c| c.worktree_for_task(task_id))?;
        let Some(rec) = rec.filter(|r| Path::new(&r.path).is_dir()) else {
            return Ok(None);
        };
        if !lands_alone(&self.task(task_id)?) {
            return Ok(None);
        }
        let (repo, cwd) = (Path::new(&rec.repo), Path::new(&rec.path));
        if !has_no_origin(self, repo).await? && self.local_origin_dir(repo).await.is_none() {
            return Ok(None);
        }
        let default = self.local_default_ref(repo).await;
        let Some(base) = default.strip_prefix("refs/heads/") else {
            return Ok(None);
        };
        let inside = ["merge-base", "--is-ancestor", &default, "HEAD"];
        // 1 = not an ancestor; anything else is git failing, which a merge would not mend.
        if self.raw(cwd, &inside).await.code != 1 {
            return Ok(None);
        }
        let lock = lock_for(&self.merging, task_id);
        let _held = lock.lock().await;
        let aside = self.copy_aside(task_id, cwd, &default).await?;
        let ff = ["merge", "--ff-only", "--quiet", &default];
        if self.merge_whole(cwd, &default, &ff).await?.code == 0 {
            self.keep_aside(task_id, base, aside)?;
            return Ok(Some(CatchUp::Merged(base.to_owned())));
        }
        drop(aside);
        if let Some((_, detail)) = self.one_name(cwd, &default).await? {
            return Ok(Some(CatchUp::OneName(base.to_owned(), detail)));
        }
        Ok(Some(
            match self.merge_one(task_id, cwd, base, &default).await? {
                None => CatchUp::Merged(base.to_owned()),
                Some((files, detail)) => {
                    tracing::info!(
                        task_id,
                        base,
                        detail,
                        "the default branch does not merge into a tree's branch"
                    );
                    CatchUp::Conflicts(base.to_owned(), files)
                }
            },
        ))
    }

    /// The branch of a main task moves to the newest default branch while no commit is on it: its
    /// leader planned it days ago, and what it waited for landed since. Whether it moved.
    pub async fn start_from_newest(&self, task_id: &str) -> Result<bool, CaptainError> {
        let rec = self.store().query(|c| c.worktree_for_task(task_id))?;
        let Some(rec) = rec.filter(|r| r.removed_at.is_none() && Path::new(&r.path).is_dir())
        else {
            return Ok(false);
        };
        if !lands_alone(&self.task(task_id)?) {
            return Ok(false);
        }
        let (repo, cwd) = (Path::new(&rec.repo), Path::new(&rec.path));
        let newest = self.fresh_default_sha(repo).await?;
        let lock = lock_for(&self.merging, task_id);
        let _held = lock.lock().await;
        let head = self.g(cwd, &["rev-parse", "HEAD"]).await?;
        if head.trim() == newest || !self.is_ancestor(repo, head.trim(), &newest).await {
            return Ok(false);
        }
        let aside = self.copy_aside(task_id, cwd, &newest).await?;
        let ff = ["merge", "--ff-only", "--quiet", &newest];
        let done = self.merge_whole(cwd, &newest, &ff).await?;
        if done.code != 0 {
            tracing::warn!(
                task_id,
                why = done.stderr.trim(),
                "a branch could not move to the newest default branch"
            );
            return Ok(false);
        }
        self.keep_aside(task_id, &self.default_branch(repo).await, aside)?;
        Ok(true)
    }

    /// Merge every finished (done) child of `parent_id` that is not on the parent's branch yet, in
    /// its worktree, one merge commit each (§19.3). A conflict is aborted and reported, never
    /// resolved here.
    pub fn integrate<'a>(
        &'a self,
        parent_id: &'a str,
    ) -> BoxFuture<'a, Result<Vec<MergeProblem>, CaptainError>> {
        Box::pin(async move {
            let lock = lock_for(&self.merging, parent_id);
            let _held = lock.lock().await;
            self.do_integrate(parent_id).await
        })
    }

    /// Why a finished subtask's work is not on its branch, the only thing that is merged. One with
    /// a PR of its own gets a card when that is delivered.
    async fn stray_work(&self, task_id: &str) -> Result<Option<String>, CaptainError> {
        Ok(match self.settle_branch(task_id).await? {
            OnBranch::Stray(why) if !self.is_pr_unit(&self.task(task_id)?)? => Some(why),
            _ => None,
        })
    }

    async fn do_integrate(&self, parent_id: &str) -> Result<Vec<MergeProblem>, CaptainError> {
        let below = self.store().query(|c| c.worktrees_below(parent_id))?;
        let here = self.repo_root_of(parent_id)?.id;
        let mut children = Vec::new();
        for w in below {
            // One in another repository delivers its own branch.
            if self.task(&w.task_id)?.intent == TaskIntent::Done
                && self.repo_root_of(&w.task_id)?.id == here
            {
                children.push(w);
            }
        }
        if children.is_empty() {
            return Ok(Vec::new());
        }
        let parent = self.ensure(parent_id).await?;
        let repo = self.repo_for(Some(parent_id)).await?;
        let repo_p = Path::new(&repo);
        let parent_path = Path::new(&parent.path);
        let mut problems = Vec::new();
        let mut more = false;
        let units = children.clone();
        for child in children {
            if !self.branch_exists(repo_p, &child.branch).await {
                continue;
            }
            let stray = self.stray_work(&child.task_id).await?;
            let contained = self
                .raw(
                    repo_p,
                    &[
                        "merge-base",
                        "--is-ancestor",
                        &format!("refs/heads/{}", child.branch),
                        &format!("refs/heads/{}", parent.branch),
                    ],
                )
                .await;
            if stray.is_none() && contained.code == 0 {
                self.note_unsaid_merge(&child, parent_path).await?;
                continue;
            }
            let failed = match stray {
                Some(why) => Some((Vec::new(), why)),
                // Cancelled or reopened while the ones before it were merged.
                None if self.task(&child.task_id)?.intent != TaskIntent::Done => continue,
                None => {
                    let failed = self
                        .merge_below(parent_id, parent_path, &child.branch)
                        .await?;
                    let conflict = failed.as_ref().is_some_and(|(files, _)| !files.is_empty());
                    if conflict && self.over_landed(parent_id, &child, &units).await? {
                        None
                    } else {
                        failed
                    }
                }
            };
            match failed {
                None => {
                    self.note_merged(&child.task_id, parent_path, &parent.branch)
                        .await?;
                    more = true;
                }
                Some((conflicts, detail)) => problems.push(MergeProblem {
                    task_id: child.task_id,
                    parent_id: parent_id.to_owned(),
                    branch: child.branch,
                    into: parent.branch.clone(),
                    conflicts,
                    detail,
                }),
            }
        }
        // One merged after it may have brought it along, its conflict resolved: a subtask whose PR
        // is stacked on this one's.
        let mut left = Vec::new();
        for p in problems {
            let own = format!("refs/heads/{}", p.branch);
            let into = format!("refs/heads/{}", p.into);
            if p.conflicts.is_empty() || !self.is_ancestor(repo_p, &own, &into).await {
                // Or it brought the answer to the conflict, and this one has grown since.
                if more
                    && !p.conflicts.is_empty()
                    && self.task(&p.task_id)?.intent == TaskIntent::Done
                    && self
                        .merge_child(parent_id, parent_path, &p.branch)
                        .await?
                        .is_none()
                {
                    self.note_merged(&p.task_id, parent_path, &p.into).await?;
                    continue;
                }
                self.report(repo_p, &p, &own, &into).await?;
                left.push(p);
            }
        }
        Ok(left)
    }

    /// A daemon that was killed between the merge of `child` and its record: the task's page showed
    /// only what had been merged before (random test, 12/27).
    async fn note_unsaid_merge(
        &self,
        child: &WorktreeRecord,
        parent_path: &Path,
    ) -> Result<(), CaptainError> {
        let tip = format!("refs/heads/{}", child.branch);
        if let Some(known) = &child.merged_sha
            && self.is_ancestor(parent_path, &tip, known).await
        {
            return Ok(());
        }
        let range = format!("{}..HEAD", child.base_sha);
        let log = [
            "log",
            "--first-parent",
            "--merges",
            "--format=%H %s",
            &range,
        ];
        let log = self.raw(parent_path, &log).await.stdout;
        let merge = log
            .lines()
            .filter_map(|l| l.split_once(' '))
            .find(|(_, s)| merged_branch(s) == Some(&child.branch));
        match merge {
            Some((sha, _)) if child.merged_sha.as_deref() != Some(sha) => {
                self.record_merge(&child.task_id, sha)
            }
            _ => Ok(()),
        }
    }

    pub(super) fn record_merge(&self, task_id: &str, sha: &str) -> Result<(), CaptainError> {
        let p = MergedParams {
            task_id: task_id.to_owned(),
            merged_sha: sha.to_owned(),
        };
        self.store()
            .command_as("system", |c, ctx| c.worktree_merged(ctx, &p))?;
        Ok(())
    }

    pub(super) async fn note_merged(
        &self,
        task_id: &str,
        parent_path: &Path,
        into: &str,
    ) -> Result<(), CaptainError> {
        let sha = self.g(parent_path, &["rev-parse", "HEAD"]).await?;
        self.record_merge(task_id, &sha)?;
        tracing::info!(
            task = task_id,
            into,
            sha,
            "subtask merged into its parent branch"
        );
        Ok(())
    }

    /// The next merge of `task_id` that conflicts is reported, also when nothing changed since.
    pub fn report_again(&self, task_id: &str) {
        self.reported
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|k| !k.starts_with(&format!("{task_id}:")));
    }

    /// Tells about a problem that is news.
    async fn report(
        &self,
        repo: &Path,
        p: &MergeProblem,
        own: &str,
        into: &str,
    ) -> Result<(), CaptainError> {
        let head = self.g(repo, &["rev-parse", own]).await?;
        let into = self.g(repo, &["rev-parse", into]).await?;
        // The version: handed over again with nothing resolved, it is news again.
        // Without it that second time reached nobody (exploratory D14).
        let task = self.task(&p.task_id)?;
        let key = format!("{}:{}:{head}:{into}", p.task_id, task.version);
        let fresh = self
            .reported
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key);
        if fresh && let Some(f) = self.on_merge_problem.get() {
            f(p);
        }
        Ok(())
    }

    /// The person's identity when git has one, else `-c` arguments for a plain Captain one: a merge
    /// must not fail for want of user.name on a fresh machine.
    pub(super) async fn ident(&self, cwd: &Path) -> Vec<String> {
        let ident = self.raw(cwd, &["var", "GIT_COMMITTER_IDENT"]).await;
        if ident.code == 0 {
            return Vec::new();
        }
        [
            "-c",
            "user.name=Quoll",
            "-c",
            "user.email=captain@localhost",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    /// A finished subtask into its parent's branch. A subtask with its own PR may start from, or
    /// have merged in, a default branch that holds a sibling's work squashed, while the parent's
    /// branch has that sibling's own commits: git sees the same lines added twice and calls it a
    /// conflict nobody has (Mac mini 12/23). With that part of the default branch merged first, only
    /// the subtask's own change is left to compare.
    pub(super) async fn merge_child(
        &self,
        parent_id: &str,
        cwd: &Path,
        branch: &str,
    ) -> Result<Option<Conflict>, CaptainError> {
        let from = self.over_rewritten(cwd, branch).await?;
        if let Some(twice) = self.one_name(cwd, &from).await? {
            return Ok(Some(twice));
        }
        let failed = self.merge_one(parent_id, cwd, branch, &from).await?;
        if failed.is_none() {
            return Ok(None);
        }
        let default = self.default_branch(cwd).await;
        let theirs = self.remote_ref(cwd, "").await;
        let name = default.strip_prefix(&theirs).unwrap_or(&default);
        // Origin's first: a person's own copy is often behind it.
        for of in [theirs.as_str(), "refs/heads/"] {
            let base = ["merge-base", &format!("{of}{name}"), &from];
            let base = self.raw(cwd, &base).await;
            let sha = base.stdout.trim();
            if base.code != 0 || self.is_ancestor(cwd, sha, "HEAD").await {
                continue;
            }
            if !self.merge_default(parent_id, cwd, name, sha).await? {
                break;
            }
            return self.merge_one(parent_id, cwd, branch, &from).await;
        }
        Ok(failed)
    }

    /// Merges the default branch, as far as `sha`, into a branch whose own work is in it squashed.
    /// Once others changed those lines too, the whole does not merge at once: git compares both with
    /// a time before either (Mac mini 12/23). It does up to the squash, where both sides say the
    /// same, and from there only the others' changes are left. `false`: it really conflicts.
    async fn merge_default(
        &self,
        parent_id: &str,
        cwd: &Path,
        name: &str,
        sha: &str,
    ) -> Result<bool, CaptainError> {
        // Every round ends with more of the default branch merged.
        while let Some((files, _)) = self.merge_one(parent_id, cwd, name, sha).await? {
            if files.is_empty() {
                return Ok(false);
            }
            let range = format!("HEAD..{sha}");
            let mut list = vec!["rev-list", "--first-parent", "-n", "100", &range, "--"];
            list.extend(files.iter().map(String::as_str));
            let steps = self.raw(cwd, &list).await.stdout;
            let mut next = None;
            for step in steps.lines().filter(|c| *c != sha) {
                let tried = self.merged_commit(cwd, "HEAD", step, None, name).await?;
                if tried.is_ok() {
                    next = Some(step);
                    break;
                }
            }
            let Some(step) = next else {
                return Ok(false);
            };
            if self.merge_one(parent_id, cwd, name, step).await?.is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// One `git merge --no-ff` of `from`, named `branch` in the message; `None` when it merged, else the conflicting files and git's output
    /// (the merge is aborted).
    pub(super) async fn merge_one(
        &self,
        task_id: &str,
        cwd: &Path,
        branch: &str,
        from: &str,
    ) -> Result<Option<Conflict>, CaptainError> {
        let aside = self.copy_aside(task_id, cwd, from).await?;
        let mut args = self.ident(cwd).await;
        args.extend([
            "merge".into(),
            "--no-ff".into(),
            "--no-edit".into(),
            // The task title is in the language the person talks to Captain in, not always the
            // repository's (dogfood #305): git's own wording, and the subjects of the commits it
            // brings, which the worker wrote for this repository.
            "--log".into(),
            "-m".into(),
            merge_of(branch),
            from.to_owned(),
        ]);
        let before = self.g(cwd, &["rev-parse", "HEAD"]).await?;
        let r = self.merge_whole(cwd, from, &refs(&args)).await?;
        if r.code == 0 {
            Box::pin(self.sign_head(cwd, &before, branch)).await;
            self.keep_aside(task_id, branch, aside)?;
            return Ok(None);
        }
        let unmerged = self
            .raw(cwd, &["diff", "--name-only", "--diff-filter=U"])
            .await;
        let conflicts: Vec<String> = unmerged
            .stdout
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_owned)
            .collect();
        let merging = self
            .raw(cwd, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])
            .await;
        if merging.code == 0 {
            let undone = self.raw(cwd, &["merge", "--abort"]).await;
            // Else every later merge says "you have not concluded your merge", and not why.
            hiccup::looked(cwd, &undone)?;
        }
        // On a full disk nothing conflicts: a worker sent to resolve it would find nothing to do.
        hiccup::looked(cwd, &r)?;
        let mut help = Vec::new();
        if line_ends::differ(cwd, from, &conflicts, &self.git_options(cwd)).await {
            help.extend(["-c".to_owned(), line_ends::ALIKE.to_owned()]);
        }
        // The file must be there until the merge is over.
        let both = self.keeps_both(cwd, "HEAD", from, &conflicts).await;
        if let Some(both) = &both {
            help.extend(["-c".to_owned(), attributes(both)]);
        }
        if !help.is_empty() {
            args.splice(0..0, help);
            let again = self.merge_whole(cwd, from, &refs(&args)).await?;
            if again.code == 0 {
                Box::pin(self.sign_head(cwd, &before, branch)).await;
                self.keep_aside(task_id, branch, aside)?;
                return Ok(None);
            }
            // The repository's own attributes say otherwise.
            let undone = self.raw(cwd, &["merge", "--abort"]).await;
            hiccup::looked(cwd, &undone)?;
        }
        Ok(Some((
            conflicts,
            format!("{}{}", r.stdout, r.stderr).trim().to_owned(),
        )))
    }
}

//! Which changes on a task's branch are its own. The commit it was cut from tells only until
//! something else is merged in: a tree that is reopened gets what landed since (`catch_up`), a
//! worker that resolves a conflict merges the other side. Compared with that first commit, the
//! other tasks' files counted as this one's, and a verifier failed it for a file another task had
//! changed (real Claude, 12/22).

use std::path::Path;

use captain_core::WorktreeRecord;
use captain_core::domains::tasks::lands_alone;
use captain_protocol::CaptainError;

use super::Worktrees;
use super::merge_subject::merged_branch;
use crate::domains::git::land::landing_of;
use crate::domains::git::send_back::logged;

/// A task's own work: `git diff base` for what has not landed, and a range for each earlier landing.
#[derive(Debug, PartialEq, Eq)]
pub struct OwnWork {
    pub base: String,
    pub landed: Vec<(String, String)>,
}

/// Read as they are, by a person and by a check.
const TEXTS: [&str; 5] = ["md", "markdown", "txt", "rst", "adoc"];

/// These end in `.txt` and change what runs: "升级 Django，页面照常打开" changed only `requirements.txt`, and
/// passed with no look at a page (exploratory TQ154, 12/28).
const SETTINGS: [&str; 5] = ["require", "constraint", "cmakelists", "packages", "runtime"];

fn is_text(file: &str) -> bool {
    let file = file.to_lowercase();
    let end = file.rsplit_once('.').map_or("", |(_, e)| e);
    TEXTS.contains(&end) && !(end == "txt" && SETTINGS.iter().any(|w| file.contains(w)))
}

impl Worktrees {
    /// What `dir` changed since `base`, when nothing but text files did.
    pub async fn only_texts(&self, dir: &Path, base: &str) -> Vec<String> {
        let changed = self.raw(dir, &["diff", "--name-only", "-z", base]).await;
        let new = ["ls-files", "-z", "--others", "--exclude-standard"];
        let new = self.raw(dir, &new).await;
        if changed.code != 0 || new.code != 0 {
            return Vec::new();
        }
        let files = changed.stdout.split('\0').chain(new.stdout.split('\0'));
        let files: Vec<String> = (files.filter(|f| !f.is_empty() && !super::is_build_junk(f)))
            .map(str::to_owned)
            .collect();
        if files.iter().all(|f| is_text(f)) {
            files
        } else {
            Vec::new()
        }
    }

    /// The ref a task's branch is compared with: its parent's branch, else the default branch.
    pub async fn compared_with(&self, repo: &Path, task_id: &str) -> Result<String, CaptainError> {
        if let Some(parent) = &self.task(task_id)?.parent_id
            && let Some(rec) = self.record_of(parent)?
            && self.branch_exists(repo, &rec.branch).await
        {
            return Ok(format!("refs/heads/{}", rec.branch));
        }
        Ok(self.default_ref(repo).await)
    }

    /// Where the branch's own commits start: the last commit it shares with the branch it goes to.
    pub async fn own_base(&self, rec: &WorktreeRecord) -> Result<String, CaptainError> {
        if let Some(base) = self.unit_base(rec).await? {
            let tip = format!("refs/heads/{}", rec.branch);
            let repo = Path::new(&rec.repo);
            return self.past_taken_in(repo, &rec.task_id, &base, &tip).await;
        }
        let repo = Path::new(&rec.repo);
        let into = self.compared_with(repo, &rec.task_id).await?;
        let mut others = vec![into.clone()];
        // A worker that mends its PR merges origin's branch, which may be ahead of the local one.
        if let Some(name) = into.strip_prefix("refs/heads/")
            && lands_alone(&self.task(&rec.task_id)?)
        {
            others.push(self.remote_ref(repo, name).await);
        } else {
            // A subtask's agent moved its branch to a main newer than the parent's branch.
            let default = self.default_branch(repo).await;
            others.push(self.remote_ref(repo, &default).await);
        }
        let tip = format!("refs/heads/{}", rec.branch);
        let mut base = rec.base_sha.clone();
        for other in others {
            let fork = self.shared_with(repo, &other, &tip).await;
            // Never an older one: the other branch was rewritten, or is behind.
            if !fork.is_empty() && fork != base && self.within(repo, &base, &fork).await {
                base = fork;
            }
        }
        // Its own commits got there without a landing on record: there is nothing to start from.
        let at = self.raw(repo, &["rev-parse", &tip]).await;
        if rec.merged_sha.is_none() && base == at.stdout.trim() {
            base.clone_from(&rec.base_sha);
        }
        let base = self.after_brought_in(rec, base).await?;
        self.past_taken_in(repo, &rec.task_id, &base, &tip).await
    }

    /// Where what the branch `tip` shares with `other` ends. An agent told to merge the finished work
    /// of another task, which `other` has too, leaves two such commits: where it began, and the other
    /// task's. From either one alone the other task's changes count as its own, so it is a commit
    /// that has both (random test, 12/26).
    pub async fn shared_with(&self, repo: &Path, other: &str, tip: &str) -> String {
        let forks = self.raw(repo, &["merge-base", "--all", other, tip]).await;
        let one = self.one_with_all(repo, forks.stdout.lines()).await;
        one.unwrap_or_default()
    }

    /// The same for a subtask with its own PR once something was merged in. Its parent's branch says
    /// nothing about that: it is what it stacks on that changed, or the default branch after the PR
    /// below landed there. A verifier counted the default branch's work as the subtask's, and the
    /// person got two cards (real Claude, 12/23).
    async fn unit_base(&self, rec: &WorktreeRecord) -> Result<Option<String>, CaptainError> {
        let unit = self.task(&rec.task_id)?;
        if !self.is_pr_unit(&unit)? {
            return Ok(None);
        }
        let repo = Path::new(&rec.repo);
        let tip = format!("refs/heads/{}", rec.branch);
        let mut base = rec.base_sha.clone();
        for below in self.stacked_on(repo, &unit).await? {
            let below = format!("refs/heads/{}", self.branch_of(&below.id));
            let fork = self.raw(repo, &["merge-base", &below, &tip]).await;
            let fork = fork.stdout.trim();
            if !fork.is_empty() && self.within(repo, &base, fork).await {
                fork.clone_into(&mut base);
            }
        }
        // The branch takes the default branch in by itself only when nothing unmerged is below it.
        let default = self.default_branch(repo).await;
        let default = self.remote_ref(repo, &default).await;
        let fork = self.raw(repo, &["merge-base", &default, &tip]).await;
        let fork = fork.stdout.trim();
        if !fork.is_empty() && !self.within(repo, fork, &base).await {
            fork.clone_into(&mut base);
        }
        let head = self.raw(repo, &["rev-parse", &tip]).await;
        Ok((base != rec.base_sha && base != head.stdout.trim()).then_some(base))
    }

    pub async fn own_work_of(&self, task_id: &str) -> Result<Option<OwnWork>, CaptainError> {
        Ok(match self.record_of(task_id)? {
            Some(rec) => Some(self.own_work(&rec).await?),
            None => None,
        })
    }

    /// Whether the directory `at` holds nothing but `base`: no commit that changes a file, and
    /// nothing uncommitted. False when git could not say.
    pub async fn same_as(&self, at: &Path, base: &str) -> bool {
        self.raw(at, &["diff", "--quiet", base, "HEAD"]).await.code == 0
            && self.dirty_files(at).await.is_ok_and(|f| f.is_empty())
    }

    /// Lines changed in each file since `base`, as `git diff --numstat -z` has them.
    pub async fn numstat(&self, at: &Path, base: &str) -> Option<String> {
        let out = self
            .raw(at, &["diff", "--numstat", "-z", base, "HEAD"])
            .await;
        (out.code == 0).then_some(out.stdout)
    }

    pub async fn own_work(&self, rec: &WorktreeRecord) -> Result<OwnWork, CaptainError> {
        let base = self.own_base(rec).await?;
        if self.unit_base(rec).await?.is_some() {
            let landed = Vec::new();
            return Ok(OwnWork { base, landed });
        }
        let mut landed = self.landings(rec).await?;
        if landed.is_empty() && rec.merged_sha.is_some() {
            // Merged by hand: which part of it was this task's is not known.
            return Ok(OwnWork {
                base: rec.base_sha.clone(),
                landed,
            });
        }
        if !landed.is_empty() && !lands_alone(&self.task(&rec.task_id)?) {
            let repo = Path::new(&rec.repo);
            let into = self.compared_with(repo, &rec.task_id).await?;
            let tip = format!("refs/heads/{}", rec.branch);
            // One diff shows it all.
            if let Some(base) = self.starts_at(repo, rec, &into, &tip).await? {
                let landed = Vec::new();
                return Ok(OwnWork { base, landed });
            }
            for (from, to) in &mut landed {
                // The merge also brought what the branch had of others.
                let (tip, _) = self.brought_by(repo, to).await;
                *from = self.past_taken_in(repo, &rec.task_id, from, &tip).await?;
            }
        }
        // Nothing else landed since its last landing: one diff shows both.
        if let Some((from, _)) = landed.pop_if(|(_, to)| *to == base) {
            return Ok(OwnWork { base: from, landed });
        }
        Ok(OwnWork { base, landed })
    }

    /// Every landing of the task that is still there, oldest first: from the commit before it to
    /// the one after. Landings in a row are one.
    pub async fn landings(
        &self,
        rec: &WorktreeRecord,
    ) -> Result<Vec<(String, String)>, CaptainError> {
        let repo = Path::new(&rec.repo);
        let into = self.compared_with(repo, &rec.task_id).await?;
        let found = if lands_alone(&self.task(&rec.task_id)?) {
            let notes = logged(self.store(), &rec.task_id)?;
            let landings = notes.iter().filter_map(|n| landing_of(n));
            landings
                .map(|(from, to)| (from.to_owned(), to.to_owned()))
                .collect()
        } else {
            self.merges_of(rec, &into).await
        };
        let mut out: Vec<(String, String)> = Vec::new();
        for (from, to) in found {
            let to = self
                .raw(repo, &["rev-parse", "--verify", "--quiet", &to])
                .await;
            let to = to.stdout.trim();
            // One the person undid is not there any more.
            if to.is_empty() || !self.within(repo, to, &into).await {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.1 == from => to.clone_into(&mut last.1),
                _ => out.push((from, to.to_owned())),
            }
        }
        Ok(out)
    }

    /// The merges of a subtask into its parent's branch (`merge_one` names them).
    pub(super) async fn merges_of(
        &self,
        rec: &WorktreeRecord,
        into: &str,
    ) -> Vec<(String, String)> {
        let range = format!("{}..{into}", rec.base_sha);
        let log = [
            "log",
            "--reverse",
            "--first-parent",
            "--merges",
            "--format=%P %H %s",
            &range,
        ];
        let log = self.raw(Path::new(&rec.repo), &log).await;
        log.stdout
            .lines()
            .filter_map(|l| {
                let mut words = l.splitn(4, ' ');
                let (before, _, merge) = (words.next()?, words.next()?, words.next()?);
                (merged_branch(words.next()?) == Some(&rec.branch))
                    .then(|| (before.to_owned(), merge.to_owned()))
            })
            .collect()
    }

    /// `old` is `new` or behind it.
    async fn within(&self, repo: &Path, old: &str, new: &str) -> bool {
        let inside = ["merge-base", "--is-ancestor", old, new];
        self.raw(repo, &inside).await.code == 0
    }
}

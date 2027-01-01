//! What a branch took in of the tasks its own task waits for. An agent starts on their first work and
//! merges the rest once they are done, as it is told to. All of that is on its branch before it is
//! on the branch the task goes to, so in 11 of 27 checks of random plans the verifier was shown
//! others' files as this task's change (12/26).

use std::collections::HashSet;
use std::path::Path;

use captain_core::WorktreeRecord;
use captain_protocol::CaptainError;

use super::Worktrees;
use super::merge_subject::merged_branch;

/// `subject` is of a merge of `branch`, by Captain or by an agent.
fn is_merge_of(subject: &str, branch: &str) -> bool {
    merged_branch(subject) == Some(branch)
        || subject
            .strip_prefix("Merge branch '")
            .and_then(|w| w.strip_prefix(branch))
            .is_some_and(|rest| rest.starts_with('\''))
}

#[derive(Debug)]
struct Merge {
    sha: String,
    before: String,
    brought: String,
    subject: String,
}

impl Worktrees {
    /// `from`, or a commit that has it and all that `tip`, a commit of the branch of `task_id`, took
    /// in from the tasks it waits for: what differs from there is the task's own.
    pub async fn past_taken_in(
        &self,
        repo: &Path,
        task_id: &str,
        from: &str,
        tip: &str,
    ) -> Result<String, CaptainError> {
        let mut theirs = self.store().query(|c| c.branches_built_on(task_id))?;
        // One with its own PR that waits for a task inside another such is cut from that one's
        // branch, with everything there (random plans in two repositories, 12/29).
        let task = self.task(task_id)?;
        if self.is_pr_unit(&task)? {
            theirs.extend(self.waits_for(&task)?.iter().map(|t| self.branch_of(&t.id)));
        }
        if theirs.is_empty() {
            return Ok(from.to_owned());
        }
        let mut all = from.to_owned();
        for m in self.merges_since(repo, task_id, tip).await? {
            if theirs.iter().any(|branch| is_merge_of(&m.subject, branch)) {
                all = self.with_merge(repo, task_id, from, all, &m).await?;
            }
        }
        // An agent with nothing of its own yet just moved on to theirs, without a merge.
        for branch in theirs {
            let branch = format!("refs/heads/{branch}");
            let shared = ["merge-base", "--all", &branch, tip];
            for sha in self.raw(repo, &shared).await.stdout.lines() {
                if !self.took_ours(repo, from, tip, &branch, sha).await {
                    all = self.with_theirs(repo, task_id, from, all, sha).await?;
                }
            }
        }
        Ok(all)
    }

    /// `all` and what `m` changed on the branch: with the conflicts solved as they were there, and
    /// right too where theirs was rewritten since an earlier merge. Where that builds on this
    /// task's own change, what was merged by itself, and nothing when that conflicts.
    async fn with_merge(
        &self,
        repo: &Path,
        task_id: &str,
        from: &str,
        all: String,
        m: &Merge,
    ) -> Result<String, CaptainError> {
        if self.is_ancestor(repo, &m.brought, &all).await {
            return Ok(all);
        }
        let ours = self.ours_inside(repo, task_id, from, &m.brought).await?;
        if ours.is_none() && self.is_ancestor(repo, &all, &m.brought).await {
            return Ok(m.brought.clone());
        }
        let files = format!("{}^{{tree}}", m.sha);
        let mut args = self.ident(repo).await;
        args.extend(["commit-tree", &files, "-p", &m.brought, "-m", "base"].map(str::to_owned));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        if let Ok(theirs) = self.g(repo, &args).await {
            let before = Some(m.before.as_str());
            let both = self
                .merged_commit(repo, &all, theirs.trim(), before, "base")
                .await;
            if let Ok(Ok(both)) = both {
                return Ok(both);
            }
        }
        self.with_theirs(repo, task_id, from, all, &m.brought).await
    }

    /// Where the work of `rec` starts when all that follows up to `tip` is its own, handed on or merged
    /// before or not. `None` once it took in anything but the work it waited for: from `into`, the
    /// branch it goes to, or from elsewhere.
    pub async fn starts_at(
        &self,
        repo: &Path,
        rec: &WorktreeRecord,
        into: &str,
        tip: &str,
    ) -> Result<Option<String>, CaptainError> {
        let start = &rec.base_sha;
        if !self.is_ancestor(repo, start, tip).await {
            return Ok(None);
        }
        let past = self.past_taken_in(repo, &rec.task_id, start, tip).await?;
        let (ours, theirs) = (format!("{start}..{tip}"), format!("{start}..{into}"));
        let line = |range: String| async move {
            let list = ["rev-list", "--first-parent", "--parents", &range];
            self.raw(repo, &list).await.stdout
        };
        let (ours, theirs) = (line(ours).await, line(theirs).await);
        let on_theirs: HashSet<&str> = theirs.lines().filter_map(|l| l.split(' ').next()).collect();
        for commit in ours.lines() {
            let mut shas = commit.split(' ');
            if shas.next().is_some_and(|sha| on_theirs.contains(sha)) {
                return Ok(None);
            }
            for brought in shas.skip(1) {
                if !self.is_ancestor(repo, brought, &past).await {
                    return Ok(None);
                }
            }
        }
        Ok(Some(past))
    }

    /// The merges on the line of `tip` since the tree began, oldest first.
    async fn merges_since(
        &self,
        repo: &Path,
        task_id: &str,
        tip: &str,
    ) -> Result<Vec<Merge>, CaptainError> {
        let root = self.repo_root_of(task_id)?.id;
        let start = self.record_of(&root)?.or(self.record_of(task_id)?);
        let range = start.map_or_else(|| tip.to_owned(), |r| format!("{}..{tip}", r.base_sha));
        let log = [
            "log",
            "--reverse",
            "--first-parent",
            "--merges",
            "--format=%H %P%x09%s",
            &range,
        ];
        let log = self.raw(repo, &log).await.stdout;
        let merges = log.lines().filter_map(|l| {
            let (shas, subject) = l.split_once('\t')?;
            let mut shas = shas.split(' ').map(str::to_owned);
            Some(Merge {
                sha: shas.next()?,
                before: shas.next()?,
                brought: shas.next()?,
                subject: subject.to_owned(),
            })
        });
        Ok(merges.collect())
    }

    /// A commit that has `all` and `more`. `None` when they conflict, or git is too old to say.
    pub(super) async fn with(&self, repo: &Path, all: &str, more: &str) -> Option<String> {
        if self.is_ancestor(repo, more, all).await {
            return Some(all.to_owned());
        }
        if self.is_ancestor(repo, all, more).await {
            return Some(more.to_owned());
        }
        let both = self.merged_commit(repo, all, more, None, "base").await;
        both.ok()?.ok()
    }

    /// Whether `sha`, which both have, is this task's work that the other branch merged. One the two
    /// lines of work share is not: an agent with nothing of its own yet just moved on to it.
    async fn took_ours(&self, repo: &Path, from: &str, tip: &str, other: &str, sha: &str) -> bool {
        self.on_line(repo, from, tip, sha).await && !self.on_line(repo, from, other, sha).await
    }

    pub(super) async fn on_line(&self, repo: &Path, from: &str, tip: &str, sha: &str) -> bool {
        let range = format!("{from}..{tip}");
        let line = ["rev-list", "--first-parent", &range];
        self.raw(repo, &line).await.stdout.lines().any(|c| c == sha)
    }

    /// One commit that has all of `heads`.
    pub(super) async fn one_with_all<'a>(
        &self,
        repo: &Path,
        mut heads: impl Iterator<Item = &'a str>,
    ) -> Option<String> {
        let mut all = heads.next()?.to_owned();
        for head in heads {
            all = self.with(repo, &all, head).await.unwrap_or(all);
        }
        Some(all)
    }
}

#[cfg(test)]
mod tests {
    use captain_core::TaskIntent;
    use captain_core::domains::tasks::AddDepParams;
    use serde_json::json;

    use super::super::tests::{Fx, fx};
    use super::*;
    use crate::testkit::{commit_file, create, set_intent, sh_git};

    /// "pages" is in a part of its own and waits for "tables", which is in another one.
    struct Two {
        f: Fx,
        base: String,
        tables: String,
        tables_at: String,
        shop: String,
        pages: String,
    }

    async fn two(first: &[(&str, &str)]) -> Two {
        let f = fx();
        let task = |title: &str, parent: Option<&String>| {
            let mut p = json!({"title": title});
            if let Some(parent) = parent {
                p["parentId"] = json!(parent);
            }
            create(&f.store, p).id
        };
        let root = task("site", None);
        let (base, shop) = (task("base", Some(&root)), task("shop", Some(&root)));
        let (tables, pages) = (task("tables", Some(&base)), task("pages", Some(&shop)));
        let dep = AddDepParams {
            blocker_id: tables.clone(),
            blocked_id: pages.clone(),
        };
        f.store
            .command_as("user", |c, ctx| c.task_add_dep(ctx, &dep))
            .unwrap();
        let tables_at = f.wt.ensure(&tables).await.unwrap().path;
        for (file, text) in first {
            commit_file(Path::new(&tables_at), file, text);
        }
        f.wt.hand_on(&tables, None).await.unwrap();
        Two {
            f,
            base,
            tables,
            tables_at,
            shop,
            pages,
        }
    }

    impl Two {
        async fn pages_at(&self) -> String {
            self.f.wt.ensure(&self.pages).await.unwrap().path
        }

        fn merges_tables(&self, at: &str) {
            let theirs = self.f.wt.branch_of(&self.tables);
            sh_git(Path::new(at), &["merge", "-q", "--no-edit", &theirs]);
        }

        async fn changed(&self, at: &str) -> Vec<String> {
            let own = self.f.wt.own_work_of(&self.pages).await.unwrap().unwrap();
            assert_eq!(own.landed, []);
            let diff = ["diff", "--name-only", &own.base, "HEAD"];
            let files = sh_git(Path::new(at), &diff);
            files.lines().map(str::to_owned).collect()
        }
    }

    #[tokio::test]
    async fn the_rest_of_what_it_waited_for_is_not_its_own() {
        let t = two(&[("tables.txt", "one\n")]).await;
        let at = t.pages_at().await;
        commit_file(Path::new(&at), "pages.txt", "x\n");
        commit_file(Path::new(&t.tables_at), "more.txt", "y\n");
        t.merges_tables(&at);
        assert_eq!(t.changed(&at).await, ["pages.txt"]);
    }

    #[tokio::test]
    async fn nor_is_it_when_nothing_of_its_own_was_there_yet() {
        let t = two(&[("tables.txt", "one\n")]).await;
        let at = t.pages_at().await;
        commit_file(Path::new(&t.tables_at), "more.txt", "y\n");
        let theirs = t.f.wt.branch_of(&t.tables);
        sh_git(Path::new(&at), &["reset", "-q", "--hard", &theirs]);
        commit_file(Path::new(&at), "pages.txt", "x\n");
        assert_eq!(t.changed(&at).await, ["pages.txt"]);
    }

    #[tokio::test]
    async fn nor_is_it_when_the_other_rewrote_its_work() {
        let t = two(&[("tables.txt", "one\n"), ("old.txt", "x\n")]).await;
        let at = t.pages_at().await;
        commit_file(Path::new(&at), "pages.txt", "x\n");
        let theirs = Path::new(&t.tables_at);
        sh_git(theirs, &["reset", "-q", "--hard", "HEAD~1"]);
        commit_file(theirs, "new.txt", "y\n");
        t.merges_tables(&at);
        assert_eq!(t.changed(&at).await, ["pages.txt"]);
    }

    /// The task's page showed the last part only of one that had handed on.
    #[tokio::test]
    async fn work_merged_in_two_goes_is_one_change() {
        let t = two(&[("tables.txt", "one\n")]).await;
        let at = t.pages_at().await;
        commit_file(Path::new(&at), "pages.txt", "x\n");
        set_intent(&t.f.store, &t.pages, TaskIntent::Done);
        assert!(t.f.wt.integrate(&t.shop).await.unwrap().is_empty());
        commit_file(Path::new(&t.tables_at), "more.txt", "y\n");
        t.merges_tables(&at);
        commit_file(Path::new(&at), "end.txt", "x\n");
        assert_eq!(t.changed(&at).await, ["end.txt", "pages.txt"]);
        assert!(t.f.wt.integrate(&t.shop).await.unwrap().is_empty());
        assert_eq!(t.changed(&at).await, ["end.txt", "pages.txt"]);
    }

    #[tokio::test]
    async fn a_merge_that_was_not_recorded_is_recorded_later() {
        let t = two(&[("tables.txt", "one\n")]).await;
        let merged = || {
            let rec = t.f.wt.record_of(&t.tables).unwrap().unwrap();
            rec.merged_sha.unwrap()
        };
        let first = merged();
        commit_file(Path::new(&t.tables_at), "more.txt", "y\n");
        set_intent(&t.f.store, &t.tables, TaskIntent::Done);
        t.f.wt.integrate(&t.base).await.unwrap();
        let last = merged();
        assert_ne!(first, last);
        // The daemon was killed before it noted the second one.
        t.f.wt.record_merge(&t.tables, &first).unwrap();
        t.f.wt.integrate(&t.base).await.unwrap();
        assert_eq!(merged(), last);
    }
}

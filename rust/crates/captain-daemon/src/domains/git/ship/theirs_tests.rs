use std::path::{Path, PathBuf};

use captain_core::{Task, TaskIntent};

use super::super::landing::tests::Setup;
use super::*;
use crate::testkit::{commit_file, sh_git};

/// A task whose branch is on origin, its PR's reviewer with a clone, and one more commit here.
struct Reviewed {
    s: Setup,
    t: Task,
    branch: String,
    /// The task's worktree.
    dir: PathBuf,
    reviewer: PathBuf,
}

async fn reviewed() -> Reviewed {
    let s = Setup::new();
    let origin = s.home.join("origin.git");
    let url = origin.to_str().unwrap();
    sh_git(&s.ws, &["clone", "-q", "--bare", ".", url]);
    sh_git(&s.ws, &["remote", "add", "origin", url]);
    let t = s.work("a", "a.txt", "one\n").await;
    let branch = s.wt.branch_of(&t.id);
    sh_git(&s.ws, &["push", "-q", "origin", &branch]);
    let reviewer = s.home.join("reviewer");
    let to = reviewer.to_str().unwrap();
    sh_git(&s.ws, &["clone", "-q", "-b", &branch, url, to]);
    let rec = s.st.query(|c| c.worktree_for_task(&t.id)).unwrap();
    let dir = PathBuf::from(rec.unwrap().path);
    commit_file(&dir, "b.txt", "later\n");
    Reviewed {
        s,
        t,
        branch,
        dir,
        reviewer,
    }
}

impl Reviewed {
    fn origin_has(&self, file: &str) -> String {
        let at = format!("{}:{file}", self.branch);
        sh_git(&self.s.home.join("origin.git"), &["show", &at])
    }

    async fn push(&self) -> bool {
        let pushed = self.s.ship.pushed(&self.t, &self.s.ws, &self.branch).await;
        pushed.unwrap()
    }
}

#[tokio::test]
async fn a_reviewers_commit_is_merged_in_and_both_go_out() {
    let r = reviewed().await;
    commit_file(&r.reviewer, "review.txt", "theirs\n");
    sh_git(&r.reviewer, &["push", "-q"]);
    // An IDE that fetches by itself must not make it look any different.
    sh_git(&r.s.ws, &["fetch", "-q", "origin"]);
    assert!(r.push().await);
    assert_eq!(r.origin_has("review.txt"), "theirs");
    assert_eq!(r.origin_has("b.txt"), "later");
    assert!(r.dir.join("review.txt").exists());
    assert!(r.s.asks().is_empty(), "{:?}", r.s.asks());
    let said = logged(&r.s.st, &r.t.id).unwrap().join("\n");
    assert!(said.contains("Somebody pushed 1 commit(s)"), "{said}");
}

#[tokio::test]
async fn a_conflict_with_a_reviewer_goes_to_the_tasks_agent() {
    let r = reviewed().await;
    commit_file(&r.reviewer, "b.txt", "theirs\n");
    sh_git(&r.reviewer, &["push", "-q"]);
    r.s.passed(&r.t);
    let head = sh_git(&r.dir, &["rev-parse", "HEAD"]);
    assert!(!r.push().await);
    assert_eq!(r.origin_has("b.txt"), "theirs");
    assert_eq!(sh_git(&r.dir, &["rev-parse", "HEAD"]), head);
    assert_eq!(sh_git(&r.dir, &["status", "--porcelain"]), "");
    let now = r.s.st.query(|c| c.task_get(&r.t.id)).unwrap().task.task;
    assert_eq!(now.intent, TaskIntent::Todo);
    let starts = r.s.started();
    let brief = &starts.last().unwrap().brief;
    let merge = format!("Run `git merge refs/remotes/origin/{}`", r.branch);
    assert!(brief.contains(&merge), "{brief}");
    assert!(r.s.asks().is_empty(), "{:?}", r.s.asks());
}

async fn rewritten_branch(fetched: bool) {
    let r = reviewed().await;
    let git = |args: &[&str]| sh_git(&r.reviewer, args);
    git(&["reset", "-q", "--soft", "origin/main"]);
    std::fs::write(r.reviewer.join("a.txt"), "other\n").unwrap();
    git(&["commit", "-q", "-a", "-m", "squashed by hand"]);
    git(&["push", "-q", "-f"]);
    let theirs = git(&["rev-parse", "HEAD"]);
    if fetched {
        sh_git(&r.s.ws, &["fetch", "-q", "origin"]);
    }
    assert!(!r.push().await);
    let origin = r.s.home.join("origin.git");
    assert_eq!(sh_git(&origin, &["rev-parse", &r.branch]), theirs);
    let asks = r.s.asks();
    assert_eq!(asks.len(), 1);
    assert!(asks[0].contains("somebody rewrote that branch"), "{asks:?}");
    // The command on the card does what it says.
    let command = asks[0].split_once("in place of theirs: ").unwrap().1;
    let mut sh = std::process::Command::new("sh");
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("GIT_") {
            sh.env_remove(k);
        }
    }
    let ran = sh
        .args(["-c", command])
        .current_dir(Path::new("/"))
        .status();
    assert!(ran.unwrap().success());
    assert_eq!(r.origin_has("b.txt"), "later");
}

#[tokio::test]
async fn a_branch_rewritten_on_origin_is_the_persons_to_decide() {
    rewritten_branch(false).await;
}

#[tokio::test]
async fn a_rewrite_is_noticed_when_it_was_fetched_already() {
    rewritten_branch(true).await;
}

impl Reviewed {
    /// GitHub's "Update with rebase", with something new on main.
    fn rebased(&self) {
        let git = |args: &[&str]| sh_git(&self.reviewer, args);
        git(&["checkout", "-q", "main"]);
        commit_file(&self.reviewer, "main.txt", "x\n");
        git(&["push", "-q", "origin", "main"]);
        git(&["fetch", "-q", "origin"]);
        git(&[
            "checkout",
            "-q",
            "-B",
            &self.branch,
            &format!("origin/{}", self.branch),
        ]);
        git(&["rebase", "-q", "main"]);
        git(&["push", "-q", "-f", "origin", &self.branch]);
    }

    fn origin_tip(&self) -> String {
        let origin = self.s.home.join("origin.git");
        sh_git(&origin, &["rev-parse", &self.branch])
    }
}

/// The task went on changing a line that is in the rebased commits.
#[tokio::test]
async fn a_branch_only_rebased_on_origin_asks_nobody() {
    let r = reviewed().await;
    r.rebased();
    let theirs = r.origin_tip();
    for text in ["two\n", "three\n"] {
        commit_file(&r.dir, "a.txt", text);
        assert!(r.push().await, "{:?}", r.s.asks());
        assert_eq!(r.origin_has("a.txt"), text.trim());
        assert_eq!(r.origin_has("b.txt"), "later");
        let origin = r.s.home.join("origin.git");
        sh_git(
            &origin,
            &["merge-base", "--is-ancestor", &theirs, &r.branch],
        );
    }
    // And a reviewer goes on from there.
    sh_git(
        &r.reviewer,
        &["pull", "-q", "--ff-only", "origin", &r.branch],
    );
    commit_file(&r.reviewer, "review.txt", "theirs\n");
    sh_git(&r.reviewer, &["push", "-q", "origin", &r.branch]);
    commit_file(&r.dir, "a.txt", "four\n");
    assert!(r.push().await, "{:?}", r.s.asks());
    assert_eq!(r.origin_has("review.txt"), "theirs");
    assert_eq!(r.origin_has("a.txt"), "four");
    assert_eq!(sh_git(&r.dir, &["status", "--porcelain"]), "");
    assert!(r.s.asks().is_empty(), "{:?}", r.s.asks());
    let said = logged(&r.s.st, &r.t.id).unwrap().join("\n");
    assert!(said.contains("Somebody rebased"), "{said}");
}

/// The same with a merge in the branch, as every tree with subtasks has, which a rebase leaves out.
/// The person has not pulled main.
#[tokio::test]
async fn a_tree_only_rebased_on_origin_asks_nobody() {
    let r = reviewed().await;
    sh_git(&r.dir, &["checkout", "-q", "-b", "kid", "HEAD~1"]);
    commit_file(&r.dir, "kid.txt", "kid\n");
    sh_git(&r.dir, &["checkout", "-q", &r.branch]);
    sh_git(&r.dir, &["merge", "-q", "--no-ff", "--no-edit", "kid"]);
    assert!(r.push().await, "{:?}", r.s.asks());
    r.rebased();
    commit_file(&r.dir, "c.txt", "more\n");
    assert!(r.push().await, "{:?}", r.s.asks());
    for file in ["b.txt", "kid.txt", "c.txt", "main.txt"] {
        assert!(!r.origin_has(file).is_empty(), "{file}");
    }
}

/// A PR whose part below was squashed on GitHub, two commits as one, and which has main merged in
/// since: rebased there, nothing says by name or by change where those two went (12/31).
#[tokio::test]
async fn a_rebase_after_the_pr_below_was_squashed_asks_nobody() {
    let r = reviewed().await;
    let git = |args: &[&str]| sh_git(&r.reviewer, args);
    commit_file(&r.dir, "own.txt", "mine\n");
    git(&["checkout", "-q", "-B", "main", "origin/main"]);
    git(&["merge", "-q", "--squash", &format!("origin/{}", r.branch)]);
    git(&["commit", "-q", "-m", "below (#1)"]);
    git(&["push", "-q", "origin", "main"]);
    sh_git(&r.dir, &["fetch", "-q", "origin"]);
    sh_git(&r.dir, &["merge", "-q", "--no-edit", "origin/main"]);
    assert!(r.push().await, "{:?}", r.s.asks());
    r.rebased();
    commit_file(&r.reviewer, "review.txt", "theirs\n");
    git(&["push", "-q", "origin", &r.branch]);
    commit_file(&r.dir, "own.txt", "mine again\n");
    assert!(r.push().await, "{:?}", r.s.asks());
    assert_eq!(r.origin_has("own.txt"), "mine again");
    assert_eq!(r.origin_has("review.txt"), "theirs");
    assert!(r.s.asks().is_empty(), "{:?}", r.s.asks());
}

/// Taking back a commit of main's has the files from before it: a branch put back to main is not that.
#[tokio::test]
async fn a_task_that_reverts_mains_commit_and_is_dropped_is_asked_about() {
    let r = reviewed().await;
    let git = |args: &[&str]| sh_git(&r.reviewer, args);
    git(&["checkout", "-q", "-B", "main", "origin/main"]);
    commit_file(&r.reviewer, "main.txt", "x\n");
    git(&["push", "-q", "origin", "main"]);
    sh_git(&r.dir, &["fetch", "-q", "origin"]);
    sh_git(&r.dir, &["merge", "-q", "--no-edit", "origin/main"]);
    sh_git(&r.dir, &["rm", "-q", "a.txt", "b.txt", "main.txt"]);
    sh_git(&r.dir, &["commit", "-q", "-m", "take all back"]);
    assert!(r.push().await, "{:?}", r.s.asks());
    git(&["push", "-q", "-f", "origin", &format!("main:{}", r.branch)]);
    commit_file(&r.dir, "own.txt", "mine\n");
    assert!(!r.push().await);
    assert!(r.s.asks()[0].contains("somebody rewrote that branch"));
}

/// Rebased, and then a commit of the task's taken back: that one stays out.
#[tokio::test]
async fn what_was_reverted_after_a_rebase_stays_out() {
    let r = reviewed().await;
    r.rebased();
    sh_git(&r.reviewer, &["revert", "--no-edit", "HEAD"]);
    sh_git(&r.reviewer, &["push", "-q", "origin", &r.branch]);
    assert!(r.push().await, "{:?}", r.s.asks());
    let files = ["ls-tree", "--name-only", &r.branch];
    let on_origin = sh_git(&r.s.home.join("origin.git"), &files);
    assert!(!on_origin.contains("a.txt"), "{on_origin}");
    assert!(on_origin.contains("b.txt"), "{on_origin}");
}

/// Rebased with one of two commits left out: that is taking something out.
#[tokio::test]
async fn a_rebase_that_drops_a_commit_is_still_asked_about() {
    let r = reviewed().await;
    assert!(r.push().await);
    r.rebased();
    sh_git(&r.reviewer, &["reset", "-q", "--hard", "HEAD~1"]);
    sh_git(&r.reviewer, &["push", "-q", "-f", "origin", &r.branch]);
    commit_file(&r.dir, "c.txt", "more\n");
    assert!(!r.push().await);
    assert!(r.s.asks()[0].contains("somebody rewrote that branch"));
}

/// The branch on origin is then only older than the task's, and git took the push (12/29).
#[tokio::test]
async fn a_commit_dropped_on_origin_does_not_come_back() {
    let r = reviewed().await;
    sh_git(&r.reviewer, &["reset", "-q", "--hard", "HEAD~1"]);
    sh_git(&r.reviewer, &["push", "-q", "-f"]);
    let theirs = sh_git(&r.reviewer, &["rev-parse", "HEAD"]);
    assert!(!r.push().await);
    let origin = r.s.home.join("origin.git");
    assert_eq!(sh_git(&origin, &["rev-parse", &r.branch]), theirs);
    let asks = r.s.asks();
    assert_eq!(asks.len(), 1);
    assert!(asks[0].contains("somebody rewrote that branch"), "{asks:?}");
}

/// Git keeps no record of where a branch was then, so nothing said that a commit was taken out.
#[tokio::test]
async fn a_dropped_commit_stays_out_where_git_is_told_to_keep_no_reflog() {
    let r = reviewed().await;
    sh_git(&r.s.ws, &["config", "core.logAllRefUpdates", "false"]);
    let theirs = format!("refs/remotes/origin/{}", r.branch);
    sh_git(&r.s.ws, &["update-ref", "-d", &theirs]);
    assert!(r.push().await);
    sh_git(&r.reviewer, &["push", "-q", "-f"]);
    commit_file(&r.dir, "c.txt", "more\n");
    assert!(!r.push().await);
    let asks = r.s.asks();
    assert!(asks[0].contains("somebody rewrote that branch"), "{asks:?}");
}

/// Black-box run, 12/23: called "somebody's commits", and merged back in.
#[tokio::test]
async fn what_the_agent_took_out_of_its_own_pushed_commit_stays_out() {
    let r = reviewed().await;
    sh_git(&r.dir, &["reset", "-q", "--soft", "main"]);
    sh_git(&r.dir, &["rm", "-q", "-f", "a.txt"]);
    sh_git(&r.dir, &["commit", "-q", "-m", "without a.txt"]);
    assert!(r.push().await);
    let files = ["ls-tree", "--name-only", &r.branch];
    let on_origin = sh_git(&r.s.home.join("origin.git"), &files);
    assert!(on_origin.contains("b.txt"), "{on_origin}");
    assert!(!on_origin.contains("a.txt"), "{on_origin}");
    assert_eq!(sh_git(&r.dir, &["status", "--porcelain"]), "");
    let said = logged(&r.s.st, &r.t.id).unwrap().join("\n");
    assert!(!said.contains("Somebody"), "{said}");
}

#[tokio::test]
async fn a_reviewers_commit_on_top_of_a_rewritten_one_still_comes_in() {
    let r = reviewed().await;
    commit_file(&r.reviewer, "review.txt", "theirs\n");
    sh_git(&r.reviewer, &["push", "-q"]);
    std::fs::write(r.dir.join("a.txt"), "amended\n").unwrap();
    sh_git(&r.dir, &["add", "-A"]);
    sh_git(&r.dir, &["reset", "-q", "--soft", "main"]);
    sh_git(&r.dir, &["commit", "-q", "-m", "all in one"]);
    assert!(r.push().await, "{:?}", r.s.asks());
    assert_eq!(r.origin_has("review.txt"), "theirs");
    assert_eq!(r.origin_has("a.txt"), "amended");
}

/// Pushed from the person's own checkout of the same repository, by them or by the chat agent: git
/// notes that push like the task's (12/31).
#[tokio::test]
async fn a_commit_added_to_the_pr_from_the_persons_folder_stays_in_it() {
    let r = reviewed().await;
    let ws = &r.s.ws;
    let theirs = format!("origin/{}", r.branch);
    sh_git(ws, &["checkout", "-q", "-b", "mine", &theirs]);
    commit_file(ws, "added.txt", "theirs\n");
    let to = format!("HEAD:{}", r.branch);
    sh_git(ws, &["push", "-q", "origin", &to]);
    // What the task itself took out still stays out.
    sh_git(&r.dir, &["reset", "-q", "--soft", "main"]);
    sh_git(&r.dir, &["rm", "-q", "-f", "a.txt"]);
    sh_git(&r.dir, &["commit", "-q", "-m", "without a.txt"]);
    assert!(r.push().await, "{:?}", r.s.asks());
    assert_eq!(r.origin_has("added.txt"), "theirs");
    assert_eq!(r.origin_has("b.txt"), "later");
    let files = ["ls-tree", "--name-only", &r.branch];
    let on_origin = sh_git(&r.s.home.join("origin.git"), &files);
    assert!(!on_origin.contains("a.txt"), "{on_origin}");
}

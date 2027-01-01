//! The repository's `pre-push` hook, for what Quoll itself pushes. Its git runs no hooks: an agent
//! in a sandbox could have written one, which would run as the person. Where agents have no sandbox
//! that protects nothing, and what may be pushed is the repository's to say (Luke, 12/31): a hook
//! refused an agent's push, and four minutes later Quoll pushed the same commit (real Claude,
//! 12/31). So there it runs before the push, as git would run it: in the folder of the branch, with
//! git's arguments and input.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use sha2::{Digest as _, Sha256};
use tokio::sync::watch;

use super::setup_left::{end_noted, forget_note, noted};
use super::{Locks, Worktrees, lock_for};
use crate::domains::git::ship::is_lfs_hook;
use crate::domains::proc::{self, Output, Spec};
use crate::domains::runs::agent_setup::AgentConfig;

const HOOK: &str = "pre-push";
/// Many a hook runs the whole test suite.
const TIMEOUT: Duration = Duration::from_secs(60 * 60);
const GRACE: Duration = Duration::from_secs(10);
/// Of what it printed, the end says why.
const TAIL: usize = 3000;
/// Starts the reason of a push that the hook did not let through.
pub(in crate::domains::git) const REFUSED: &str = "the repository's pre-push hook refused it: ";
/// Said of a push that was no longer wanted when its hook had run.
pub(in crate::domains::git) const UNWANTED: &str = "not pushed: the task was taken up again";
/// A script without `#!`: git gives it to the shell.
const NO_FORMAT: &str = "(os error 8)";
const NO_SHA: &str = "0000000000000000000000000000000000000000";

/// What hooks let through, so that a push that is tried again does not run them again.
#[derive(Debug, Default)]
pub(super) struct Passed {
    seen: Mutex<HashSet<String>>,
    running: Locks,
}

/// One push, as git tells the hook of it.
pub(super) struct Pushing<'a> {
    pub remote: &'a str,
    pub url: &'a str,
    /// A ref, or a commit.
    pub from: &'a str,
    pub sha: &'a str,
    pub branch: &'a str,
    /// Where the branch is on the remote, as last seen; empty when it is not there.
    pub there: &'a str,
}

/// The pre-push hook git would run from `dir`. Not the one of Git LFS: `ship/lfs.rs` does what it
/// does.
fn hook_in(dir: &Path) -> Option<PathBuf> {
    let runs = |f: &Path| {
        std::fs::metadata(f).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    let file = dir.join(HOOK);
    // husky puts a wrapper for every hook into `.husky/_`, which runs `.husky/<hook>` if there is
    // one.
    let husky = dir.ends_with(".husky/_");
    if !runs(&file) || (husky && !dir.with_file_name(HOOK).is_file()) {
        return None;
    }
    let lfs = std::fs::read_to_string(&file).is_ok_and(|text| is_lfs_hook(&text));
    (!lfs).then_some(file)
}

/// `text` without the colours that lefthook prints also where nothing shows them.
fn without_colours(text: &str) -> String {
    let mut parts = text.split("\u{1b}[");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |mut plain, part| {
        let ends = part.find(|c: char| ('@'..='~').contains(&c));
        plain.push_str(ends.map_or("", |at| &part[at + 1..]));
        plain
    })
}

/// The end of what the hook printed, whole lines.
fn said(out: &Output) -> String {
    let all = format!("{}\n{}", out.stdout.trim(), out.stderr.trim());
    let all = without_colours(&all);
    let all = all.trim();
    let from = all.len().saturating_sub(TAIL);
    let end = all.char_indices().find(|(i, _)| *i >= from);
    let end = end.map_or("", |(i, _)| &all[i..]);
    match end.split_once('\n') {
        Some((_, rest)) if from > 0 => rest.to_owned(),
        _ => end.to_owned(),
    }
}

impl Worktrees {
    /// Whether the repository's hooks run on what Quoll pushes.
    fn runs_hooks(&self) -> bool {
        let home = self.d.worktrees_dir.parent();
        home.is_some_and(|h| AgentConfig::load(h).frees_checks())
    }

    /// Whether `repo` has such a hook that does not run on what Quoll pushes.
    pub async fn skips_hook(&self, repo: &Path) -> bool {
        !self.runs_hooks() && self.hook_for(repo, repo).await.is_some()
    }

    /// The hook git would run in `dir`, a folder of `repo`.
    async fn hook_for(&self, repo: &Path, dir: &Path) -> Option<PathBuf> {
        // Asked per scope: the `core.hooksPath` Quoll passes to every git would answer otherwise.
        for scope in ["--local", "--global", "--system"] {
            // With a file named, git leaves out what that file includes: many set it only for the
            // folders of their work.
            let args = [
                "config",
                "--includes",
                scope,
                "--type=path",
                "--get",
                "core.hooksPath",
            ];
            let set = self.raw(repo, &args).await;
            if set.code == 0 && !set.stdout.trim().is_empty() {
                return hook_in(&dir.join(set.stdout.trim()));
            }
        }
        let args = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
        let common = self.raw(repo, &args).await;
        (common.code == 0)
            .then(|| hook_in(&Path::new(common.stdout.trim()).join("hooks")))
            .flatten()
    }

    /// Where `branch` is checked out, else the repository's own folder.
    async fn folder_of(&self, repo: &Path, branch: &str) -> PathBuf {
        let list = self.raw(repo, &["worktree", "list", "--porcelain"]).await;
        let wanted = format!("branch refs/heads/{branch}");
        let dir = list.stdout.split("\n\n").find_map(|w| {
            let dir = w.lines().next()?.strip_prefix("worktree ")?;
            w.lines().any(|l| l == wanted).then(|| PathBuf::from(dir))
        });
        dir.filter(|d| d.is_dir())
            .unwrap_or_else(|| repo.to_owned())
    }

    /// Notes the process of the hook at work in `dir`.
    fn hook_file(&self, dir: &Path) -> PathBuf {
        let sum = Sha256::digest(dir.to_string_lossy().as_bytes());
        let name = sum.iter().take(8).fold(String::new(), |mut name, b| {
            let _ = write!(name, "{b:02x}");
            name
        });
        self.in_progress_dir().join(format!("hook-{name}"))
    }

    /// What the hook has against the push, as git would report it; `None`: nothing, or there is no
    /// hook. `own` is the branch whose folder it runs in.
    pub(super) async fn hook_refuses(
        &self,
        repo: &Path,
        own: &str,
        p: &Pushing<'_>,
    ) -> Option<Output> {
        // Nothing goes out.
        if p.sha == p.there || !self.runs_hooks() {
            return None;
        }
        let dir = self.folder_of(repo, own).await;
        let hook = self.hook_for(repo, &dir).await?;
        let key = format!("{}\n{}\n{}", hook.display(), p.sha, p.branch);
        let running = lock_for(&self.hook_passed.running, &dir.to_string_lossy());
        let _held = running.lock().await;
        let seen = || {
            let seen = self.hook_passed.seen.lock();
            seen.unwrap_or_else(PoisonError::into_inner)
        };
        if seen().contains(&key) {
            return None;
        }
        let there = if p.there.is_empty() { NO_SHA } else { p.there };
        let input = format!("{} {} refs/heads/{} {there}\n", p.from, p.sha, p.branch);
        let env = self.d.git_env.clone().unwrap_or_else(proc::host_env);
        let env = env.into_iter().filter(|(k, _)| !k.starts_with("GIT_"));
        tracing::info!(hook = %hook.display(), dir = %dir.display(), branch = p.branch, "running the repository's hook");
        let env: BTreeMap<_, _> = env.collect();
        let file = hook.to_string_lossy();
        let to = [p.remote, p.url];
        // The hook of a daemon that was killed is still at work: beside it, tests that share a port
        // or a database failed, and the agent was sent back for that (exploratory test, 12/31).
        let note = self.hook_file(&dir);
        end_noted(&note).await;
        let run = async |program: &str, args: &[&str]| {
            let (tell, pid) = watch::channel(0);
            let hook = proc::run(Spec {
                program,
                args: args.iter().map(|a| (*a).to_owned()).collect(),
                cwd: Some(&dir),
                env: env.clone(),
                stdin: Some(&input),
                timeout: TIMEOUT,
                grace: Some(GRACE),
                linger: Some(GRACE),
                pid: Some(&tell),
                ..Spec::default()
            });
            Box::pin(noted(&note, pid, hook)).await
        };
        let mut out = run(&file, &to).await;
        if out.code == proc::NOT_STARTED && out.stderr.contains(NO_FORMAT) {
            out = run("sh", &[&file, p.remote, p.url]).await;
        }
        forget_note(&note);
        if out.code == 0 {
            seen().insert(key);
            return None;
        }
        let mut why = said(&out);
        if out.timed_out {
            why = format!("it did not end within an hour. {why}");
        } else if why.is_empty() {
            why = format!("it ended with {} and printed nothing", out.code);
        }
        tracing::warn!(
            branch = p.branch,
            code = out.code,
            why,
            "the repository's hook refused a push"
        );
        out.stderr = format!("{REFUSED}{why}");
        Some(out)
    }
}

#[cfg(test)]
#[path = "pre_push_tests.rs"]
mod tests;

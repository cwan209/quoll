//! Signs the commits Quoll makes, where the person signs theirs. Many companies take only signed
//! commits: those of the agents were, since git does it by itself, and the merges between them were
//! not, so nothing made of subtasks could be pushed (exploratory test, 1/1).
//!
//! A commit is made without a signature first and then made again with one: a key that asks for a
//! passphrase nobody types must never stop a merge.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::Worktrees;
use super::pin::refs;
use crate::domains::git::cmd::{GitOptions, GitPin, git};

/// Long enough to type a passphrase or touch a key.
const LIMIT: Duration = Duration::from_secs(30);
/// How long a repository whose key did not work is left alone: each try may ask the person.
const PAUSE: Duration = Duration::from_secs(600);

/// Repositories whose key did not work, and when.
pub(super) type NoKey = Mutex<HashMap<PathBuf, Instant>>;

/// Programs git runs to sign. Set in the repository itself, an agent may have written them.
const PROGRAMS: &str = r"^gpg\.(.*\.)?(program|defaultkeycommand)$";

/// The value git would go by without the one that every call of Quoll's starts with. `skip`: a
/// scope that does not count.
fn wants(values: &str, skip: &str) -> bool {
    let set = values.lines().filter_map(|l| l.split_once('\t'));
    let mut set = set.filter(|(scope, _)| *scope != "command" && *scope != skip);
    set.next_back().is_some_and(|(_, v)| v == "true")
}

fn is_signed(commit: &str) -> bool {
    commit
        .lines()
        .take_while(|l| !l.is_empty())
        .any(|l| l.starts_with("gpgsig"))
}

impl Worktrees {
    async fn signs(&self, at: &Path) -> bool {
        let values = [
            "config",
            "--show-scope",
            "--type=bool",
            "--get-all",
            "commit.gpgsign",
        ];
        // Tests do not ask for the key of the person who runs them.
        let skip = if cfg!(test) { "global" } else { "" };
        if !wants(&self.raw(at, &values).await.stdout, skip) {
            return false;
        }
        let programs = ["config", "--show-scope", "--get-regexp", PROGRAMS];
        let programs = self.raw(at, &programs).await;
        // 1 = there are none.
        programs.code <= 1
            && programs
                .stdout
                .lines()
                .all(|l| l.starts_with("global") || l.starts_with("system"))
    }

    /// `sha`, a commit Quoll has just made and nothing points at yet, with the person's signature.
    /// `sha` itself where they do not sign, or it does not work now.
    pub(super) async fn signed(&self, at: &Path, sha: String) -> String {
        if !self.signs(at).await {
            return sha;
        }
        let opts = self.git_options(at);
        let repo = match &opts.pin {
            Some(GitPin::At { common_dir, .. }) => common_dir.clone(),
            _ => at.to_owned(),
        };
        let paused = {
            let none = self.no_key.lock().unwrap_or_else(PoisonError::into_inner);
            none.get(&repo).is_some_and(|t| t.elapsed() < PAUSE)
        };
        if paused {
            return sha;
        }
        let commit = self.raw(at, &["cat-file", "commit", &sha]).await;
        if commit.code != 0 || is_signed(&commit.stdout) {
            return sha;
        }
        let what = self
            .raw(at, &["log", "-1", "--format=%T%n%P%n%B", &sha])
            .await;
        let mut lines = what.stdout.splitn(3, '\n');
        let (Some(tree), Some(parents), Some(message)) = (lines.next(), lines.next(), lines.next())
        else {
            return sha;
        };
        let mut args = self.ident(at).await;
        args.extend(["commit-tree", "-S", tree].map(str::to_owned));
        for p in parents.split_whitespace() {
            args.extend(["-p".to_owned(), p.to_owned()]);
        }
        args.extend(["-m".to_owned(), message.trim_end().to_owned()]);
        let opts = GitOptions {
            timeout: Some(LIMIT),
            ..opts
        };
        let made = Box::pin(git(at, &refs(&args), &opts)).await;
        let new = made.stdout.trim();
        if made.code == 0 && !new.is_empty() {
            return new.to_owned();
        }
        tracing::warn!(at = %at.display(), why = made.stderr.trim(), "could not sign a commit");
        let mut none = self.no_key.lock().unwrap_or_else(PoisonError::into_inner);
        none.insert(repo, Instant::now());
        sha
    }

    /// The same for the commit that git made in the worktree `cwd`, on top of `before`. `from`: what
    /// was merged. Its files are the same, so nothing but HEAD moves.
    pub(super) async fn sign_head(&self, cwd: &Path, before: &str, from: &str) {
        let made = ["rev-parse", "HEAD", "HEAD^1"];
        let made = self.raw(cwd, &made).await.stdout;
        // Already up to date: that commit may be somebody's, or on GitHub.
        let Some((head, parent)) = made.trim().split_once('\n') else {
            return;
        };
        if parent != before {
            return;
        }
        let new = self.signed(cwd, head.to_owned()).await;
        if new == head {
            return;
        }
        // `made_here` tells by these words who made a commit.
        let why = format!("merge {from}: Merge made by Quoll, signed");
        let moved = ["update-ref", "-m", &why, "HEAD", &new, head];
        let moved = self.raw(cwd, &moved).await;
        if moved.code != 0 {
            tracing::warn!(cwd = %cwd.display(), why = moved.stderr.trim(), "a merge stays unsigned");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::restack::tests::stack;
    use super::*;
    use crate::testkit::{commit_file, sh_git};

    #[test]
    fn only_what_the_person_set_counts() {
        let ours = "command\tfalse\n";
        assert!(!wants(ours, ""));
        assert!(wants(&format!("global\ttrue\n{ours}"), ""));
        assert!(!wants(&format!("global\ttrue\n{ours}"), "global"));
        assert!(!wants(&format!("global\ttrue\nlocal\tfalse\n{ours}"), ""));
        assert!(!wants("", ""));
    }

    fn key(at: &Path) -> String {
        let file = at.join("key");
        let made = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&file)
            .status()
            .unwrap();
        assert!(made.success());
        file.to_string_lossy().into_owned()
    }

    #[tokio::test]
    async fn merges_are_signed_where_the_person_signs() {
        let s = stack().await;
        let dir = s.upper_dir.as_path();
        let old = sh_git(dir, &["rev-parse", "HEAD"]);
        commit_file(dir, "theirs.txt", "theirs\n");
        sh_git(dir, &["branch", "theirs"]);
        sh_git(dir, &["reset", "-q", "--hard", &old]);
        commit_file(dir, "mine.txt", "mine\n");
        let mine = sh_git(dir, &["rev-parse", "HEAD"]);
        let commit = |sha: &str| sh_git(dir, &["cat-file", "commit", sha]);
        let merge = || async {
            let wt = &s.worktrees;
            let m = wt.merged_commit(&s.repo, &mine, "theirs", None, "Merge branch 'theirs'");
            m.await.unwrap().unwrap()
        };
        let merge_here = || async {
            sh_git(dir, &["reset", "-q", "--hard", &mine]);
            let m = s.worktrees.merge_one(&s.upper.id, dir, "theirs", "theirs");
            assert!(m.await.unwrap().is_none());
            assert_eq!(sh_git(dir, &["status", "--porcelain"]), "");
            sh_git(dir, &["rev-parse", "HEAD"])
        };
        let set = |k: &str, v: &str| sh_git(&s.repo, &["config", k, v]);
        assert!(!is_signed(&commit(&merge().await)));
        assert!(!is_signed(&commit(&merge_here().await)));

        set("gpg.format", "ssh");
        let keys = tempfile::tempdir().unwrap();
        set("user.signingkey", &key(keys.path()));
        set("commit.gpgsign", "true");
        assert!(is_signed(&commit(&merge().await)));
        let head = merge_here().await;
        let text = commit(&head);
        assert!(is_signed(&text), "{text}");
        assert!(text.contains(&format!("parent {mine}")), "{text}");
        assert!(text.contains("Merge branch 'theirs'"), "{text}");
        // Nothing to merge any more: the commit there stays.
        let again = s.worktrees.merge_one(&s.upper.id, dir, "theirs", "theirs");
        assert!(again.await.unwrap().is_none());
        assert_eq!(sh_git(dir, &["rev-parse", "HEAD"]), head);

        // A program that an agent may have put there is not run.
        set("gpg.ssh.program", "/bin/false");
        assert!(!is_signed(&commit(&merge().await)));
        sh_git(&s.repo, &["config", "--unset", "gpg.ssh.program"]);
        // A key that does not work: merged all the same, and not tried again at once.
        set("gpg.format", "openpgp");
        set("user.signingkey", "nobody");
        assert!(!is_signed(&commit(&merge_here().await)));
        assert_eq!(s.worktrees.no_key.lock().unwrap().len(), 1);
    }
}

//! Files git ignores that a task needs: `.env`, a local settings file. A worktree has only what is
//! committed, so every task's checks failed for want of them (exploratory test 12/27). A repository
//! says which ones in `.worktreeinclude`, as it does for Claude Code and others: patterns as in
//! `.gitignore`, and only files that git ignores are copied. Nothing is copied unasked, since these
//! files hold secrets and may point the tests at something real; a check that fails for want of one
//! says so.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::Worktrees;
use super::aside::copy;
use super::copied::Copied;

pub const LIST: &str = ".worktreeinclude";
/// More are a tool's output that a pattern caught by mistake.
const MAX_FILES: usize = 2000;
/// A settings file; a larger one is something else.
const MAX_ENV: u64 = 64 * 1024;
/// Shorter names (`PORT`, `ENV`) stand in any output.
const MIN_KEY: usize = 6;

impl Worktrees {
    /// Copies what `.worktreeinclude` in the person's checkout names and the worktree lacks, or has
    /// from before the person changed it; what to note about it. Not only for a new worktree: a check
    /// that fails for want of such a file says to list it, and its task never got it (exploratory
    /// test, 12/28).
    pub async fn copy_included(&self, path: &Path, repo: &Path) -> Result<Option<String>, String> {
        if path == repo || !repo.join(LIST).is_file() {
            return Ok(None);
        }
        let from = format!("--exclude-from={LIST}");
        let listed = ["ls-files", "-z", "--others", "--ignored", &from];
        let files = match self.g(repo, &listed).await {
            Ok(f) => f,
            Err(e) => return Err(format!("could not read `{LIST}`: {e}.")),
        };
        let mut before = Copied::read(self.git_dir_of(path));
        let files = files.split('\0');
        let files = files.filter(|f| is_free(path, f) || before.outdated(repo, path, f));
        let files = self.ignored_twice(path, repo, files).await;
        if files.len() > MAX_FILES {
            let n = files.len();
            return Err(format!(
                "`{LIST}` names {n} files, more than {MAX_FILES}: none copied."
            ));
        }
        let mut done = Vec::new();
        for f in files {
            if let Err(e) = copy(&repo.join(&f), &path.join(&f)) {
                return Err(format!("could not copy `{f}` of `{LIST}`: {e}."));
            }
            before.note(path, &f);
            done.push(f);
        }
        if !done.is_empty() {
            before.write();
        }
        let first: Vec<_> = done.iter().take(5).map(|f| format!("`{f}`")).collect();
        let more = match done.len().saturating_sub(5) {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        Ok((!done.is_empty()).then(|| format!("copied {}{more} (`{LIST}`).", first.join(", "))))
    }

    /// Those of `files` that git ignores in both places, so that no agent commits one.
    async fn ignored_twice<'a>(
        &self,
        path: &Path,
        repo: &Path,
        files: impl Iterator<Item = &'a str>,
    ) -> Vec<String> {
        let mut out: Vec<String> = files
            .filter(|f| !f.is_empty() && !f.split('/').any(|p| p == "node_modules"))
            .map(str::to_owned)
            .collect();
        for dir in [repo, path] {
            let mut ignored = BTreeSet::new();
            for chunk in out.chunks(200) {
                let mut args = vec!["-c", "core.quotePath=false", "check-ignore", "--"];
                args.extend(chunk.iter().map(String::as_str));
                let said = self.raw(dir, &args).await.stdout;
                ignored.extend(said.lines().map(str::to_owned));
            }
            out.retain(|f| ignored.contains(f));
        }
        out
    }

    /// The settings of Playwright that are committed at `path`.
    pub async fn test_settings(&self, path: &Path) -> Vec<PathBuf> {
        let args = ["ls-files", "-z", "--", ":(glob)**/playwright*.config.*"];
        let files = self.g(path, &args).await.unwrap_or_default();
        let files = files.split('\0').filter(|f| !f.is_empty());
        files.map(|f| path.join(f)).collect()
    }

    /// Why a check may have failed at `path`: `output` names a setting that the person's checkout
    /// has in an ignored `.env` file and this worktree has not.
    pub async fn missing_setting(&self, path: &Path, repo: &Path, output: &str) -> Option<String> {
        let listed = [
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--",
            ":(glob)**/.env*",
        ];
        let files = self.g(repo, &listed).await.ok()?;
        let missing = files.split('\0').filter(|f| is_free(path, f));
        for f in self.ignored_twice(path, repo, missing).await {
            let at = repo.join(&f);
            if !at.metadata().is_ok_and(|m| m.len() <= MAX_ENV) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&at) else {
                continue;
            };
            // Never what it is set to.
            let named = names_file(output, &f).then_some(f.as_str());
            let Some(name) = named.or_else(|| keys(&text).find(|k| has_word(output, k))) else {
                continue;
            };
            let at = at.display();
            let what = if named.is_some() {
                format!("The person's checkout has {at}")
            } else {
                format!("`{name}` is set in {at}")
            };
            return Some(format!(
                "{what}, which git ignores, so this worktree has no copy of it. Quoll copies such files when the repository lists them in `{LIST}`, and then checks again by itself."
            ));
        }
        None
    }
}

/// Nothing is at `file`, and no link on the way there: it can lead out of the worktree.
fn is_free(dir: &Path, file: &str) -> bool {
    !through_a_link(dir, file) && std::fs::symlink_metadata(dir.join(file)).is_err()
}

pub(super) fn through_a_link(dir: &Path, file: &str) -> bool {
    let is_link = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_symlink());
    let up = Path::new(file).ancestors().skip(1);
    up.map(|p| dir.join(p)).any(|p| p != dir && is_link(&p))
}

fn keys(env: &str) -> impl Iterator<Item = &str> {
    env.lines()
        .filter_map(|l| {
            let l = l.trim_start();
            Some(l.strip_prefix("export ").unwrap_or(l).split_once('=')?.0)
        })
        .map(str::trim)
        .filter(|k| k.len() >= MIN_KEY && k.chars().all(is_key_char))
}

fn is_key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn has_word(text: &str, word: &str) -> bool {
    text.split(|c| !is_key_char(c)).any(|w| w == word)
}

/// `cat: .env: No such file`, not `process.env.PORT`.
fn names_file(text: &str, file: &str) -> bool {
    let part = |c: char| is_key_char(c) || c == '.';
    text.match_indices(file).any(|(i, _)| {
        let (before, after) = (text.get(..i), text.get(i + file.len()..));
        !before.is_some_and(|b| b.ends_with(part)) && !after.is_some_and(|a| a.starts_with(part))
    })
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, read_to_string, write};

    use serde_json::json;

    use super::super::tests::fx;
    use super::*;
    use crate::testkit::{commit_file, create, sh_git};

    #[tokio::test]
    async fn the_listed_ignored_files_come_along() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        commit_file(&ws, ".gitignore", ".env\n/certs/\nnode_modules\n*.log\n");
        commit_file(
            &ws,
            LIST,
            "# what a task needs\n.env\n/certs/\nopen.txt\n设置.log\n",
        );
        for d in ["web", "certs/dev", "node_modules/x"] {
            create_dir_all(ws.join(d)).unwrap();
        }
        let files = [
            ".env",
            "web/.env",
            "certs/dev/a.pem",
            "设置.log",
            "node_modules/x/.env",
            "b.log",
        ];
        for file in files.iter().chain(&["open.txt"]) {
            write(ws.join(file), "KEY=1\n").unwrap();
        }
        let t = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        let p = Path::new(&w.path);
        for file in &files[..4] {
            assert_eq!(read_to_string(p.join(file)).unwrap(), "KEY=1\n", "{file}");
        }
        for file in ["node_modules", "b.log", "open.txt"] {
            assert!(!p.join(file).exists(), "{file}");
        }
        assert_eq!(sh_git(p, &["status", "--porcelain"]), "");
    }

    /// Exploratory test, 12/28.
    #[tokio::test]
    async fn what_is_listed_or_changed_later_comes_too() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        commit_file(&ws, ".gitignore", ".env*\n");
        let t = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        let p = Path::new(&w.path);
        let bring = async || f.wt.copy_included(p, &ws).await.unwrap();
        let text = |file: &str| read_to_string(p.join(file)).unwrap();
        for file in [".env", ".env.test"] {
            write(ws.join(file), "A=1\n").unwrap();
        }
        assert_eq!(bring().await, None, "nobody listed them");
        write(ws.join(LIST), ".env*\n").unwrap();
        assert!(bring().await.unwrap().contains("`.env`, `.env.test`"));
        assert_eq!(bring().await, None, "there already");
        // The agent has its own by now; the person adds a line to both.
        write(p.join(".env.test"), "A=mine\n").unwrap();
        for file in [".env", ".env.test"] {
            write(ws.join(file), "A=1\nB=2\n").unwrap();
        }
        assert_eq!(
            bring().await.as_deref(),
            Some("copied `.env` (`.worktreeinclude`).")
        );
        assert_eq!(text(".env"), "A=1\nB=2\n");
        assert_eq!(text(".env.test"), "A=mine\n");
        assert_eq!(bring().await, None);
    }

    #[tokio::test]
    async fn a_file_the_branch_would_commit_stays_away() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        commit_file(&ws, LIST, ".env\nconf/.env\n");
        // Ignored in the person's checkout only: not yet committed.
        write(ws.join(".gitignore"), ".env\n").unwrap();
        write(ws.join(".env"), "KEY=1\n").unwrap();
        let t = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        assert!(!Path::new(&w.path).join(".env").exists());
    }

    #[tokio::test]
    async fn a_failure_names_the_setting_and_not_its_value() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        commit_file(&ws, ".gitignore", ".env*\n");
        write(ws.join(".env"), "# x\nPORT=1\nexport DATABASE_URL=s3cret\n").unwrap();
        let t = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        let p = Path::new(&w.path);
        let why = async |out: &str| f.wt.missing_setting(p, &ws, out).await;
        let said = why("KeyError: 'DATABASE_URL'").await.unwrap();
        assert!(said.starts_with("`DATABASE_URL` is set in "), "{said}");
        assert!(!said.contains("s3cret"));
        assert_eq!(why("2 tests failed, PORT 1, MY_DATABASE_URL").await, None);
        let said = why("cat: .env: No such file").await.unwrap();
        assert!(said.starts_with("The person's checkout has "), "{said}");
        assert_eq!(why("process.env.PORT, .env.local, app.env").await, None);
        write(p.join(".env"), "").unwrap();
        assert_eq!(why("KeyError: 'DATABASE_URL'").await, None);
    }

    #[test]
    fn no_way_through_a_link() {
        let d = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/tmp", d.path().join("conf")).unwrap();
        assert!(!is_free(d.path(), "conf/.env"));
        assert!(!is_free(d.path(), "conf"));
        assert!(is_free(d.path(), "other/.env"));
    }
}

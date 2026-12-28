//! Git keeps a `.lock` file beside what it writes, and leaves it there when it is killed: a power
//! cut, or Quoll killed together with its agents. From then on every commit in that worktree was
//! refused. An agent handed over without its last files, and a tree's merge stood still with a
//! card that asked the person to delete a file inside `.git` (exploratory test, 12/27).

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::Worktrees;
use super::pin::pin_repo;
use crate::domains::git::cmd::GitPin;
use crate::domains::lsof::lsof_whole;

/// Programs other than git hold such a lock for a moment only, and are not looked for.
const YOUNG: Duration = Duration::from_secs(2);

/// Which file it is, so that one made anew under the same name is told apart.
type Which = (u64, i64, i64);

fn which(lock: &Path) -> Option<Which> {
    let m = lock.symlink_metadata().ok()?;
    m.is_file().then(|| (m.ino(), m.mtime(), m.mtime_nsec()))
}

fn is_young(lock: &Path) -> bool {
    let changed = lock.symlink_metadata().and_then(|m| m.modified());
    changed.is_ok_and(|at| at.elapsed().unwrap_or_default() < YOUNG)
}

/// Those only a git at work in this worktree takes: its own, and its branch's.
fn locks(git_dir: &Path, common_dir: &Path) -> Vec<(PathBuf, Which)> {
    let own = std::fs::read_dir(git_dir).into_iter().flatten().flatten();
    let mut all: Vec<PathBuf> = own.map(|e| e.path()).collect();
    all.retain(|p| p.extension().is_some_and(|e| e == "lock"));
    let head = std::fs::read_to_string(git_dir.join("HEAD")).unwrap_or_default();
    // Agents can write HEAD: nothing outside the branches.
    if let Some(branch) = head.trim().strip_prefix("ref: refs/heads/")
        && !branch
            .split('/')
            .any(|part| part.is_empty() || part == "..")
    {
        all.push(common_dir.join(format!("refs/heads/{branch}.lock")));
    }
    let all = all.into_iter();
    all.filter_map(|p| Some((p.clone(), which(&p)?))).collect()
}

/// `lsof -Fcn` of the working directories: whether a git works in one of `dirs`.
fn git_works_in(listed: &str, dirs: &[PathBuf]) -> bool {
    let mut git = false;
    for line in listed.lines() {
        if let Some(program) = line.strip_prefix('c') {
            git = program.starts_with("git");
        } else if let Some(dir) = line.strip_prefix('n')
            && git
            && dirs.iter().any(|d| Path::new(dir).starts_with(d))
        {
            return true;
        }
    }
    false
}

impl Worktrees {
    /// Removes the locks that a killed git left in Quoll's own worktree `path`. Those of a git that
    /// is still at work, such as a commit whose hook runs, stay, and so do all where nobody can
    /// tell.
    pub async fn clear_dead_locks(&self, path: &Path) {
        if !self.is_owned(path) {
            return;
        }
        let Ok(GitPin::At {
            git_dir,
            common_dir,
            ..
        }) = self.pin_worktree(path)
        else {
            return;
        };
        let left = locks(&git_dir, &common_dir);
        let mut dirs = vec![path.to_owned(), git_dir];
        dirs.extend(path.canonicalize());
        remove_dead(left, &dirs).await;
    }

    /// The same for the lock of `remote_ref` in the person's repository, which only a fetch or a
    /// push takes: while it lay there, every new task began from the old main, and nobody heard.
    /// Whether it is gone.
    pub(super) async fn clear_remote_lock(&self, repo: &Path, remote_ref: &str) -> bool {
        let Ok(GitPin::At { common_dir, .. }) = pin_repo(repo) else {
            return false;
        };
        let named = |part: &str| !part.is_empty() && part != "..";
        if !remote_ref.starts_with("refs/remotes/") || !remote_ref.split('/').all(named) {
            return false;
        }
        let lock = common_dir.join(format!("{remote_ref}.lock"));
        let Some(was) = which(&lock) else {
            return true;
        };
        // Whoever works in any checkout of it may fetch.
        let mut dirs = vec![repo.to_owned(), common_dir.clone()];
        let others = std::fs::read_dir(common_dir.join("worktrees"));
        for other in others.into_iter().flatten().flatten() {
            let at = std::fs::read_to_string(other.path().join("gitdir")).unwrap_or_default();
            dirs.extend(Path::new(at.trim()).parent().map(Path::to_owned));
        }
        dirs.retain(|d| d.is_absolute());
        let real: Vec<PathBuf> = dirs.iter().filter_map(|d| d.canonicalize().ok()).collect();
        dirs.extend(real);
        remove_dead(vec![(lock.clone(), was)], &dirs).await;
        !lock.exists()
    }
}

/// Removes those of `left` that nobody has any more: no git works in one of `dirs`.
async fn remove_dead(mut left: Vec<(PathBuf, Which)>, dirs: &[PathBuf]) {
    if left.iter().any(|(p, _)| is_young(p)) {
        tokio::time::sleep(YOUNG).await;
        left.retain(|(p, was)| which(p) == Some(*was));
    }
    if left.is_empty() {
        return;
    }
    // Whoever made them is in this list if it still lives: they were there before it.
    let Some(listed) = lsof_whole(&["-d", "cwd", "-Fcn"]).await else {
        return;
    };
    if git_works_in(&listed, dirs) {
        return;
    }
    for (lock, was) in left {
        if which(&lock) == Some(was) && std::fs::remove_file(&lock).is_ok() {
            tracing::warn!(lock = %lock.display(), "removed the lock of a git that was killed");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Child, Command, Stdio};

    use serde_json::json;

    use super::super::tests::fx;
    use super::*;
    use crate::testkit::create;

    /// As a commit is while its hook runs.
    fn waiting_git(dir: &str) -> Child {
        Command::new("git")
            .args(["cat-file", "--batch"])
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    }

    #[tokio::test]
    async fn only_the_locks_of_a_git_that_is_gone_are_removed() {
        let f = fx();
        let a = create(&f.store, json!({"title": "a"})).id;
        let b = create(&f.store, json!({"title": "b"})).id;
        let w = f.wt.ensure(&a).await.unwrap();
        f.wt.ensure(&b).await.unwrap();
        let common = f.tmp.path().join("ws/.git");
        let mine = [
            common.join(format!("worktrees/{a}/index.lock")),
            common.join(format!("worktrees/{a}/HEAD.lock")),
            common.join(format!("refs/heads/{}.lock", w.branch)),
        ];
        let others = [
            common.join(format!("worktrees/{b}/index.lock")),
            common.join("index.lock"),
        ];
        for lock in mine.iter().chain(&others) {
            std::fs::write(lock, "").unwrap();
        }
        let mut git = waiting_git(&w.path);
        f.wt.clear_dead_locks(Path::new(&w.path)).await;
        assert!(mine.iter().all(|l| l.exists()));

        git.kill().unwrap();
        git.wait().unwrap();
        // As a start does.
        f.wt.ensure(&a).await.unwrap();
        assert!(!mine.iter().any(|l| l.exists()));
        assert!(others.iter().all(|l| l.exists()));
    }

    #[tokio::test]
    async fn the_lock_of_a_fetch_that_is_gone_is_removed() {
        let f = fx();
        let id = create(&f.store, json!({"title": "a"})).id;
        let w = f.wt.ensure(&id).await.unwrap();
        let repo = f.tmp.path().join("ws");
        let origin = "refs/remotes/origin/main";
        let lock = repo.join(format!(".git/{origin}.lock"));
        std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
        std::fs::write(&lock, "").unwrap();
        // An agent's, in its worktree: it may be the one that fetches.
        let mut git = waiting_git(&w.path);
        assert!(!f.wt.clear_remote_lock(&repo, origin).await);
        git.kill().unwrap();
        git.wait().unwrap();
        assert!(f.wt.clear_remote_lock(&repo, origin).await);
        assert!(!lock.exists());

        let theirs = repo.join(".git/refs/heads/main.lock");
        std::fs::write(&theirs, "").unwrap();
        for odd in ["refs/heads/main", "refs/remotes/../heads/main"] {
            assert!(!f.wt.clear_remote_lock(&repo, odd).await);
        }
        assert!(theirs.exists());
    }

    #[test]
    fn a_git_elsewhere_does_not_count() {
        let dirs = [PathBuf::from("/h/worktrees/t_1")];
        assert!(git_works_in("p1\ncgit\nn/h/worktrees/t_1/src\n", &dirs));
        let other = "p1\ncgit\nn/h/worktrees/t_12\np2\ncnode\nn/h/worktrees/t_1\n";
        assert!(!git_works_in(other, &dirs));
    }
}

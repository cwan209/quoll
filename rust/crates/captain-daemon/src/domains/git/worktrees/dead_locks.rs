//! Git keeps a `.lock` file beside what it writes, and leaves it there when it is killed: a power
//! cut, or Quoll killed together with its agents. From then on every commit in that worktree was
//! refused. An agent handed over without its last files, and a tree's merge stood still with a
//! card that asked the person to delete a file inside `.git` (exploratory test, 12/27).

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::Worktrees;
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
        let mut left = locks(&git_dir, &common_dir);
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
        let mut dirs = vec![path.to_owned(), git_dir];
        dirs.extend(path.canonicalize());
        if git_works_in(&listed, &dirs) {
            return;
        }
        for (lock, was) in left {
            if which(&lock) == Some(was) && std::fs::remove_file(&lock).is_ok() {
                tracing::warn!(lock = %lock.display(), "removed the lock of a git that was killed");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use serde_json::json;

    use super::super::tests::fx;
    use super::*;
    use crate::testkit::create;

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
        // A git that waits, as a commit does for its hook.
        let mut git = Command::new("git")
            .args(["cat-file", "--batch"])
            .current_dir(&w.path)
            .env_remove("GIT_DIR")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        f.wt.clear_dead_locks(Path::new(&w.path)).await;
        assert!(mine.iter().all(|l| l.exists()));

        git.kill().unwrap();
        git.wait().unwrap();
        // As a start does.
        f.wt.ensure(&a).await.unwrap();
        assert!(!mine.iter().any(|l| l.exists()));
        assert!(others.iter().all(|l| l.exists()));
    }

    #[test]
    fn a_git_elsewhere_does_not_count() {
        let dirs = [PathBuf::from("/h/worktrees/t_1")];
        assert!(git_works_in("p1\ncgit\nn/h/worktrees/t_1/src\n", &dirs));
        let other = "p1\ncgit\nn/h/worktrees/t_12\np2\ncnode\nn/h/worktrees/t_1\n";
        assert!(!git_works_in(other, &dirs));
    }
}

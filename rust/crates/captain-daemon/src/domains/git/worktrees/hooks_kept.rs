//! All worktrees of a repository share its hooks. `pre-commit install`, run by an agent in its
//! worktree, writes a hook that starts the Python of that worktree. Once the worktree was removed the
//! person could not commit in their own checkout: "`pre-commit` not found" (exploratory test, 12/27).
//! So the hooks are copied before an agent works there, and one that needs a worktree that is gone
//! is what it was before. No other hook is touched.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

use super::Worktrees;
use crate::own_lock::lock;

/// Larger than any script; what is not copied is not put back either.
const LARGEST: u64 = 1024 * 1024;

/// The hooks in `dir` by name, but for git's own samples. Links are not followed.
fn hooks(dir: &Path) -> Vec<String> {
    let all = fs::read_dir(dir).into_iter().flatten().flatten();
    all.filter(|e| {
        e.metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= LARGEST)
    })
    .filter_map(|e| e.file_name().into_string().ok())
    .filter(|n| !n.ends_with(".sample") && !n.starts_with(TEMPORARY))
    .collect()
}

const TEMPORARY: &str = ".quoll-";
const ASIDE: &str = ".legacy";

/// Its mode too, and never half of it.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let part = to.with_file_name(format!("{TEMPORARY}{name}"));
    fs::copy(from, &part)?;
    fs::rename(&part, to)
}

/// Which worktrees below `dirs` (one directory, by the names it has) a hook names.
fn names(hook: &Path, dirs: &[PathBuf]) -> Vec<PathBuf> {
    let text = String::from_utf8_lossy(&fs::read(hook).unwrap_or_default()).into_owned();
    let mut found = Vec::new();
    for dir in dirs {
        let start = format!("{}/", dir.display());
        for rest in text.split(&start).skip(1) {
            let end = |c: char| !(c.is_ascii_alphanumeric() || "_-.".contains(c));
            let name = rest.split(end).next().unwrap_or_default();
            found.push(dir.join(name));
        }
    }
    found
}

/// Puts back what was there before (`kept`) for each hook that names a worktree that is gone.
fn give_back(now: &Path, kept: &Path, worktrees: &[PathBuf]) -> io::Result<()> {
    if !kept.exists() {
        return Ok(());
    }
    for name in hooks(now) {
        let (hook, before) = (now.join(&name), kept.join(&name));
        let needs = names(&hook, worktrees);
        if needs.is_empty() || needs.iter().any(|w| w.exists()) {
            continue;
        }
        // Where pre-commit puts the hook it finds. If it was there before, it is an older story.
        let aside = format!("{name}{ASIDE}");
        let set_aside = fs::read(now.join(&aside)).ok();
        if set_aside.is_some() && set_aside != fs::read(kept.join(&aside)).ok() {
            fs::rename(now.join(aside), &hook)?;
        } else if !before.exists() {
            fs::remove_file(&hook)?;
        } else if fs::read(&before)? == fs::read(&hook)? {
            continue;
        } else {
            copy(&before, &hook)?;
        }
        tracing::info!(hook = %hook.display(), "a hook needed a removed worktree: it is as before");
    }
    Ok(())
}

/// Copies the hooks to `kept`, but for those an agent put there since the last time.
fn keep(now: &Path, kept: &Path, worktrees: &[PathBuf]) -> io::Result<()> {
    // One from before there was a copy may be all the person has: that is how it was.
    let first = !kept.exists();
    fs::create_dir_all(kept)?;
    for name in hooks(kept) {
        if !now.join(&name).exists() {
            fs::remove_file(kept.join(name))?;
        }
    }
    for name in hooks(now) {
        let hook = now.join(&name);
        // One set aside goes by the hook that took its place.
        let decides = now.join(name.trim_end_matches(ASIDE));
        let agents = |h: &Path| !names(h, worktrees).is_empty();
        if first || !(agents(&hook) || agents(&decides)) {
            copy(&hook, &kept.join(name))?;
        }
    }
    Ok(())
}

/// A file name for the repository with this git directory.
pub(super) fn id_of(common: &Path) -> String {
    let mut id = String::new();
    for b in Sha256::digest(common.to_string_lossy().as_bytes()) {
        let _ = write!(id, "{b:02x}");
    }
    id
}

impl Worktrees {
    /// Before a worktree of `repo` is made, and with `new: false` after one was removed.
    pub(super) async fn mind_hooks(&self, repo: &Path, new: bool) {
        self.mind_checkout(repo, new).await;
        let Some(common) = self.common_dir(repo).await else {
            return;
        };
        let id = id_of(Path::new(&common));
        let kept = self.d.worktrees_dir.with_file_name("hooks-before").join(id);
        let now = Path::new(&common).join("hooks");
        let mut worktrees = vec![self.d.worktrees_dir.clone()];
        if let Ok(real) = self.d.worktrees_dir.canonicalize()
            && real != self.d.worktrees_dir
        {
            worktrees.push(real);
        }
        let _held = lock(&self.hooks);
        let done = give_back(&now, &kept, &worktrees).and_then(|()| {
            if new {
                keep(&now, &kept, &worktrees)
            } else {
                Ok(())
            }
        });
        if let Err(e) = done {
            tracing::warn!(repo = %repo.display(), error = %e, "the repository's hooks were not looked after");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dirs {
        _home: tempfile::TempDir,
        now: PathBuf,
        kept: PathBuf,
        worktrees: Vec<PathBuf>,
    }

    fn dirs() -> Dirs {
        let home = tempfile::tempdir().unwrap();
        let [now, kept, worktrees] = ["hooks", "kept", "worktrees"].map(|d| home.path().join(d));
        fs::create_dir_all(&now).unwrap();
        fs::create_dir_all(worktrees.join("t_1")).unwrap();
        Dirs {
            now,
            kept,
            worktrees: vec![worktrees],
            _home: home,
        }
    }

    impl Dirs {
        fn write(&self, name: &str, text: &str) {
            fs::write(self.now.join(name), text).unwrap();
        }
        fn installs(&self, name: &str, task: &str) {
            let python = self.worktrees[0].join(task).join(".venv/bin/python");
            self.write(name, &format!("INSTALL_PYTHON='{}'\n", python.display()));
        }
        fn begins(&self) {
            give_back(&self.now, &self.kept, &self.worktrees).unwrap();
            keep(&self.now, &self.kept, &self.worktrees).unwrap();
        }
        fn ends(&self, task: &str) {
            fs::remove_dir_all(self.worktrees[0].join(task)).unwrap();
            give_back(&self.now, &self.kept, &self.worktrees).unwrap();
        }
        fn read(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.now.join(name)).ok()
        }
    }

    #[test]
    fn what_an_agent_installed_goes_with_its_worktree() {
        let d = dirs();
        d.write("commit-msg", "theirs\n");
        d.write("pre-push", "theirs\n");
        d.begins();
        d.installs("pre-commit", "t_1");
        d.installs("commit-msg", "t_1");
        d.write("commit-msg.legacy", "theirs\n");
        // Written since, by the person or an agent: it needs no worktree.
        d.write("pre-push", "newer\n");
        fs::create_dir_all(d.worktrees[0].join("t_2")).unwrap();
        d.begins();
        assert!(d.read("pre-commit").is_some(), "its worktree is there");
        d.ends("t_1");
        assert_eq!(d.read("pre-commit"), None);
        assert_eq!(d.read("commit-msg").as_deref(), Some("theirs\n"));
        assert_eq!(d.read("commit-msg.legacy"), None);
        assert_eq!(d.read("pre-push").as_deref(), Some("newer\n"));
    }

    #[test]
    fn one_the_person_wrote_meanwhile_is_back_in_its_place() {
        let d = dirs();
        d.begins();
        d.write("pre-commit.legacy", "theirs\n");
        d.installs("pre-commit", "t_1");
        d.begins();
        d.ends("t_1");
        assert_eq!(d.read("pre-commit").as_deref(), Some("theirs\n"));
        assert_eq!(d.read("pre-commit.legacy"), None);
    }

    #[test]
    fn one_set_aside_long_ago_stays_there() {
        let d = dirs();
        d.write("pre-commit.legacy", "old\n");
        d.write("pre-commit", "theirs\n");
        d.begins();
        d.installs("pre-commit", "t_1");
        d.ends("t_1");
        assert_eq!(d.read("pre-commit").as_deref(), Some("theirs\n"));
        assert_eq!(d.read("pre-commit.legacy").as_deref(), Some("old\n"));
    }

    #[test]
    fn one_from_before_there_was_a_copy_stays() {
        let d = dirs();
        d.installs("pre-commit", "t_0");
        let was = d.read("pre-commit");
        d.begins();
        d.ends("t_1");
        assert_eq!(d.read("pre-commit"), was);
    }
}

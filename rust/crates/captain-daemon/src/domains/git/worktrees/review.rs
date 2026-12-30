//! Copies to read a change in (Luke 12/30: he had an agent copy the code with the whole diff
//! uncommitted, so that `GoLand` marks what changed). A copy is a git worktree of its own at the
//! commit the change starts from, with the changed files written and nothing committed: every
//! editor's change marks and commit view then show the change, whoever committed parts of it. The
//! task's own worktree and the person's checkout stay as they are.
//!
//! Opened again, a copy follows the change, in place, so the editor's window stays. One the person
//! edited is never written to or removed: the change then gets a new copy beside it.
//!
//! All copies lie in one folder, so an editor that asks whether to trust a folder is told once.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use captain_protocol::CaptainError;
use serde::{Deserialize, Serialize};

use super::making::admin_dir;
use super::pin::refs;
use super::{Worktrees, exists, internal, is_build_junk, mkdir_private};

/// A copy nobody opened for this long goes.
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 3600);

/// The change to show: from the commit `base` to the files in `tree`.
#[derive(Debug, Clone)]
pub struct Change {
    /// Whose change it is; one copy each.
    pub key: String,
    /// What the copy's folder is called: an editor shows it as the project's name.
    pub name: String,
    pub repo: PathBuf,
    pub base: String,
    pub tree: String,
    /// The worktree `tree` was read from: it holds the bytes on disk, past no filter (LFS), of
    /// what is not committed there.
    pub from: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    pub path: PathBuf,
    /// An older copy that stays because the person edited it.
    pub edited: Option<PathBuf>,
}

/// What a copy was made from, in a file beside it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    key: String,
    repo: PathBuf,
    base: String,
    tree: String,
    /// Its files right after they were written: what differs from these is the person's. Empty while
    /// it is being made.
    seen: String,
    opened_s: u64,
}

fn seconds(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// What an editor writes into any folder it opens.
fn is_editors(path: &str) -> bool {
    path.split('/')
        .any(|p| matches!(p, ".idea" | ".vscode" | ".DS_Store"))
        || Path::new(path).extension().is_some_and(|e| e == "iml")
}

impl Worktrees {
    /// Beside the worktrees' real folder, which has no hidden one above it (`worktrees_place`).
    fn copies_dir(&self) -> PathBuf {
        let dir = &self.d.worktrees_dir;
        let real = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
        real.with_file_name("review-copies")
    }

    fn records(&self) -> Vec<(PathBuf, Record)> {
        let files = std::fs::read_dir(self.copies_dir()).into_iter().flatten();
        let mut all: Vec<(PathBuf, Record)> = files
            .filter_map(|e| {
                let file = e.ok()?.path();
                file.extension().filter(|x| *x == "json")?;
                let read = serde_json::from_slice(&std::fs::read(&file).ok()?);
                Some((file.with_extension(""), read.ok()?))
            })
            .collect();
        // The one opened last first.
        all.sort_by(|a, b| (b.1.opened_s, &b.0).cmp(&(a.1.opened_s, &a.0)));
        all
    }

    /// The copy that shows `change`: the one there is, brought up to date, or a new one. The caller
    /// asks for one at a time.
    pub async fn review_copy(&self, change: &Change) -> Result<Copy, CaptainError> {
        let mut edited = None;
        for (path, mut rec) in self.records() {
            if rec.key != change.key || rec.repo != change.repo {
                continue;
            }
            if !exists(&path) {
                forget(&path);
                continue;
            }
            if rec.seen.is_empty() {
                self.remove_copy(&rec.repo, &path).await;
                continue;
            }
            if rec.base != change.base || rec.tree != change.tree {
                if self.is_edited(&path, &rec).await {
                    edited.get_or_insert(path);
                    continue;
                }
                match self.renew(&path, &rec.seen, change).await {
                    Ok(seen) => rec = change.record(seen),
                    Err(e) => {
                        tracing::warn!(path = %path.display(), error = %e, "a review copy could not follow its change");
                        continue;
                    }
                }
            }
            rec.opened_s = seconds(SystemTime::now());
            remember(&path, &rec)?;
            return Ok(Copy { path, edited });
        }
        let path = self.new_copy(change).await?;
        Ok(Copy { path, edited })
    }

    async fn new_copy(&self, change: &Change) -> Result<PathBuf, CaptainError> {
        let dir = self.copies_dir();
        mkdir_private(&dir)?;
        let free = |p: &PathBuf| !exists(p) && admin_dir(&change.repo, p).is_none();
        let path = (1..1000)
            .map(|n| match n {
                1 => dir.join(&change.name),
                n => dir.join(format!("{}-{n}", change.name)),
            })
            .find(free)
            .ok_or_else(|| internal(format!("no free name in {}", dir.display())))?;
        let at = path.to_string_lossy();
        let add = ["worktree", "add", "--quiet", "--detach", &at, &change.base];
        remember(&path, &change.record(String::new()))?;
        let made = async {
            self.g(&change.repo, &add).await?;
            self.write(&path, "HEAD", change).await
        };
        match made.await {
            Ok(seen) => remember(&path, &change.record(seen)).map(|()| path.clone()),
            Err(e) => {
                self.remove_copy(&change.repo, &path).await;
                Err(e)
            }
        }
    }

    /// Writes the change over the files of `from`, which the copy has now, and leaves it
    /// uncommitted: `-N` shows a new file as added, not as one git does not know.
    async fn write(&self, dir: &Path, from: &str, to: &Change) -> Result<String, CaptainError> {
        let with = match to.from {
            Some(_) => self.as_bytes(dir).await,
            None => Vec::new(),
        };
        let git = async |args: &[&str]| {
            let mut all = refs(&with);
            all.extend(args);
            self.once_free(dir, &all).await
        };
        self.lay_over(dir, &with, from, &to.tree).await?;
        git(&["reset", "--quiet", "-N", &to.base]).await?;
        if let Some(own) = to.from.as_deref() {
            self.as_on_disk(own, dir, [from, &to.base], &to.tree)
                .await?;
        }
        let now = self.files_now(dir).await;
        let now = now.ok_or_else(|| internal("it changes a submodule"))?;
        Ok(now.id)
    }

    /// The config that leaves every file's bytes as they are.
    async fn as_bytes(&self, dir: &Path) -> Vec<String> {
        let mut with = self.no_filters(dir).await;
        with.extend(["-c", "core.autocrlf=false"].map(str::to_owned));
        with
    }

    /// `tree` has what the task committed as git keeps it: a large file as its pointer. The files
    /// themselves are in the worktree.
    async fn as_on_disk(
        &self,
        own: &Path,
        dir: &Path,
        before: [&str; 2],
        tree: &str,
    ) -> Result<(), CaptainError> {
        let mut changed = String::new();
        for b in before {
            let args = ["diff-tree", "-r", "-z", "--name-only", b, tree];
            changed += &self.g(dir, &args).await?;
            changed.push('\0');
        }
        let (own, dir) = (own.to_path_buf(), dir.to_path_buf());
        let copy = move || {
            let size = |p: &Path| {
                let found = std::fs::symlink_metadata(p).ok()?;
                found.is_file().then_some(found.len())
            };
            for name in changed.split('\0').filter(|p| !p.is_empty()) {
                let (theirs, here) = (own.join(name), dir.join(name));
                let (Some(a), Some(b)) = (size(&theirs), size(&here)) else {
                    continue;
                };
                // One that is the same stays: an editor would read it again.
                if a != b || std::fs::read(&theirs).ok() != std::fs::read(&here).ok() {
                    std::fs::copy(&theirs, &here).map_err(|e| internal(format!("{name}: {e}")))?;
                }
            }
            Ok(())
        };
        let copied = tokio::task::spawn_blocking(copy).await;
        copied.map_err(|e| internal(e.to_string()))?
    }

    async fn renew(&self, dir: &Path, seen: &str, to: &Change) -> Result<String, CaptainError> {
        // The index as the files are, so that git writes only those that differ now.
        self.once_free(dir, &["read-tree", seen]).await?;
        self.refresh(dir, &self.as_bytes(dir).await).await;
        let written = self.write(dir, seen, to).await;
        if written.is_err() {
            // Uncommitted again, as it was.
            self.raw(dir, &["reset", "--quiet", "-N"]).await;
        }
        written
    }

    /// Whether the copy holds anything the person did; also when git cannot say.
    async fn is_edited(&self, dir: &Path, rec: &Record) -> bool {
        let Some(now) = self.files_now(dir).await else {
            return true;
        };
        if now.commit != rec.base {
            return true;
        }
        let args = ["diff-tree", "-r", "-z", "--name-only", &rec.seen, &now.id];
        let differ = self.g(dir, &args).await;
        differ.map_or(true, |d| {
            d.split('\0').any(|p| !p.is_empty() && !is_editors(p))
        })
    }

    /// Whether files git ignores lie in the copy that a person may have put there.
    async fn holds_ignored(&self, dir: &Path) -> bool {
        let args = [
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
        ];
        let found = self.g(dir, &args).await;
        found.map_or(true, |f| {
            f.split('\0')
                .any(|p| !p.is_empty() && !is_editors(p) && !is_build_junk(p))
        })
    }

    /// Removes the copies nobody opened for a week and nobody edited. The caller holds back
    /// [`Self::review_copy`] meanwhile.
    pub async fn clear_copies(&self, now: SystemTime) -> usize {
        let mut gone = 0;
        for (path, rec) in self.records() {
            if !exists(&path) {
                forget(&path);
                continue;
            }
            if rec.seen.is_empty() {
                self.remove_copy(&rec.repo, &path).await;
                continue;
            }
            // GoLand writes this one while it has the folder open.
            let used = std::fs::metadata(path.join(".idea/workspace.xml"))
                .and_then(|m| m.modified())
                .map_or(0, seconds)
                .max(rec.opened_s);
            if seconds(now).saturating_sub(used) < KEPT_FOR.as_secs()
                || self.is_edited(&path, &rec).await
                || self.holds_ignored(&path).await
            {
                continue;
            }
            self.remove_copy(&rec.repo, &path).await;
            gone += usize::from(!exists(&path));
        }
        gone
    }

    async fn remove_copy(&self, repo: &Path, path: &Path) {
        let at = path.to_string_lossy();
        let r = self
            // Twice: git locks one it has not finished.
            .raw(repo, &["worktree", "remove", "--force", "--force", &at])
            .await;
        if exists(path) {
            tracing::warn!(path = %at, why = r.stderr.trim(), "review copy not removed");
        } else {
            forget(path);
        }
    }
}

impl Change {
    fn record(&self, seen: String) -> Record {
        Record {
            key: self.key.clone(),
            repo: self.repo.clone(),
            base: self.base.clone(),
            tree: self.tree.clone(),
            seen,
            opened_s: seconds(SystemTime::now()),
        }
    }
}

/// `<copy>.json`: a name may hold a dot of its own.
fn record_file(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".json");
    name.into()
}

fn remember(path: &Path, rec: &Record) -> Result<(), CaptainError> {
    let file = record_file(path);
    let text = serde_json::to_vec(rec).map_err(|e| internal(e.to_string()))?;
    std::fs::write(&file, text).map_err(|e| internal(format!("{}: {e}", file.display())))
}

fn forget(path: &Path) {
    let _ = std::fs::remove_file(record_file(path));
}

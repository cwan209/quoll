//! Uncommitted files that are in the way of a merge into a task's worktree. A check that rewrites a
//! lockfile or writes a report leaves them there, and so does the verifier. Then a later subtask
//! changed the same file: git refused the merge, and the whole tree stood still (exploratory test,
//! 12/29). They were there when the task was checked and were not in its result, so the merge goes
//! on without them; a copy is kept.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use captain_core::{RunRole, RunState};
use captain_protocol::CaptainError;

use super::aside::{copy, kept_dir};
use super::{Worktrees, internal};
use crate::domains::git::checkout_state::half_way;
use crate::domains::git::line_ends::settle;

/// What a check started may write a moment after its verdict.
const SLACK: Duration = Duration::from_secs(2);

/// Whether a change of `theirs` cannot be written with `file` there: the same one, or one of them
/// is a directory of the other.
fn meet(file: &str, theirs: &str) -> bool {
    let under = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|r| r.starts_with('/'));
    let file = file.trim_end_matches('/');
    file == theirs || under(file, theirs) || under(theirs, file)
}

impl Worktrees {
    /// Before `from` is merged into `cwd`. What was written after the last check is left alone, and
    /// everything while the task's worker lives: git then refuses the merge, and a card says so.
    pub(super) async fn clear_way(
        &self,
        task_id: &str,
        cwd: &Path,
        from: &str,
    ) -> Result<(), CaptainError> {
        if self.dirty_files(cwd).await?.is_empty() {
            return Ok(());
        }
        settle(cwd, &self.git_options(cwd)).await;
        let dirty = self.dirty_files(cwd).await?;
        let range = format!("HEAD...{from}");
        let theirs = ["diff", "--no-renames", "--name-only", "-z", &range];
        let theirs = self.raw(cwd, &theirs).await.stdout;
        let theirs: Vec<&str> = theirs.split('\0').filter(|f| !f.is_empty()).collect();
        let files: Vec<&str> = dirty
            .iter()
            .map(String::as_str)
            .filter(|f| theirs.iter().any(|t| meet(f, t)))
            .collect();
        if half_way(cwd, &self.git_options(cwd)).await.is_some() {
            return Ok(());
        }
        self.unstage(task_id, cwd).await?;
        if files.is_empty() {
            return Ok(());
        }
        let Some(checked) = self.checked_last(task_id)? else {
            return Ok(());
        };
        let newer = |f: &&str| {
            let at = cwd.join(f).symlink_metadata().and_then(|m| m.modified());
            at.is_ok_and(|at| at > checked + SLACK)
        };
        if files.iter().any(newer) {
            return Ok(());
        }
        let kept = kept_dir(&self.d.worktrees_dir, task_id)?;
        for f in &files {
            let there = cwd.join(f);
            if there.symlink_metadata().is_ok() {
                copy(&there, &kept.path().join(f))
                    .map_err(|e| internal(format!("could not keep a copy of {f}: {e}")))?;
            }
        }
        for some in files.chunks(200) {
            self.back_to_head(cwd, some).await?;
        }
        self.log_note(
            task_id,
            format!(
                "Uncommitted files left from the last check were in the way of merged work: {}. They were not part of the result. Copies are in {}",
                files.join(", "),
                kept.keep().display()
            ),
        )
    }

    async fn back_to_head(&self, cwd: &Path, files: &[&str]) -> Result<(), CaptainError> {
        let on = |args: &[&'static str]| -> Vec<String> {
            let args = ["--literal-pathspecs"].iter().chain(args).chain(&["--"]);
            args.chain(files).map(|a| (*a).to_owned()).collect()
        };
        let git = async |args: Vec<String>| -> Result<String, CaptainError> {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            self.g(cwd, &args).await
        };
        git(on(&["reset", "--quiet", "HEAD"])).await?;
        let tracked = git(on(&["ls-files", "-z"])).await?;
        let tracked: Vec<&str> = tracked.split('\0').filter(|f| !f.is_empty()).collect();
        if !tracked.is_empty() {
            let mut back = vec!["--literal-pathspecs", "checkout", "--quiet", "HEAD", "--"];
            back.extend(&tracked);
            self.g(cwd, &back).await?;
        }
        for f in files.iter().filter(|f| !tracked.contains(f)) {
            let there = cwd.join(f);
            if there.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
                std::fs::remove_file(&there)
                    .map_err(|e| internal(format!("could not take {f} out of the way: {e}")))?;
            }
        }
        Ok(())
    }

    /// When the task was last judged; `None`: never, or an agent of its own is at work there.
    fn checked_last(&self, task_id: &str) -> Result<Option<SystemTime>, CaptainError> {
        let last = self.store().query(|c| {
            let busy = c.runs_active()?.into_iter().any(|r| {
                r.run.task_id.as_deref() == Some(task_id)
                    && matches!(r.run.role, RunRole::Worker | RunRole::Leader)
                    && r.run.state != RunState::Idle
            });
            Ok::<_, CaptainError>(if busy {
                None
            } else {
                c.verdict_list(task_id)?.into_iter().next()
            })
        })?;
        Ok(last
            .and_then(|v| crate::clock::ms_from_iso(&v.created_at))
            .and_then(|ms| u64::try_from(ms).ok())
            .map(|ms| UNIX_EPOCH + Duration::from_millis(ms)))
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{File, read, write};
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use captain_core::domains::verdicts::RecordVerdictParams;
    use serde_json::json;

    use super::super::tests::{Fx, fx};
    use super::meet;
    use crate::testkit::{commit_file, create, sh_git};

    #[test]
    fn a_file_meets_itself_and_what_is_under_it() {
        assert!(meet("a/b", "a/b") && meet("a", "a/b") && meet("a/b", "a"));
        assert!(!meet("a", "ab") && !meet("a/b", "a/c"));
    }

    /// A parent whose worktree holds a changed `lock` and a new `report`, and a subtask's branch
    /// that commits both. `after`: written after the last check.
    async fn left_there(f: &Fx, after: bool) -> (String, String, String) {
        commit_file(&f.tmp.path().join("ws"), "lock", "1\n");
        let up = create(&f.store, json!({"title": "up"})).id;
        let at = f.wt.ensure(&up).await.unwrap().path;
        let kid = create(&f.store, json!({"title": "kid", "parentId": up})).id;
        let kid = f.wt.ensure(&kid).await.unwrap();
        commit_file(Path::new(&kid.path), "lock", "2\n");
        commit_file(Path::new(&kid.path), "report", "new\n");
        let v: RecordVerdictParams = serde_json::from_value(json!({
            "taskId": up, "runId": null, "verifierRunId": null, "stage": "commands",
            "result": "pass", "summary": "ok"
        }))
        .unwrap();
        f.store
            .command_as("system", |c, ctx| c.verdict_record(ctx, &v))
            .unwrap();
        for file in ["lock", "report", "other"] {
            let file = Path::new(&at).join(file);
            write(&file, "by the check\n").unwrap();
            // The clock of these tests stands still, long ago or not.
            let when = if after {
                SystemTime::now() + Duration::from_secs(4_000_000_000)
            } else {
                SystemTime::UNIX_EPOCH + Duration::from_secs(1)
            };
            let file = File::options().write(true).open(&file).unwrap();
            file.set_modified(when).unwrap();
        }
        (up, at, kid.branch)
    }

    #[tokio::test]
    async fn what_a_check_wrote_is_not_in_the_way_of_a_merge() {
        let f = fx();
        let (up, at, branch) = left_there(&f, false).await;
        let at = Path::new(&at);
        assert!(f.wt.merge_child(&up, at, &branch).await.unwrap().is_none());
        assert_eq!(read(at.join("lock")).unwrap(), b"2\n");
        assert_eq!(read(at.join("report")).unwrap(), b"new\n");
        assert_eq!(f.wt.dirty_files(at).await.unwrap(), ["other"]);
        let kept = f.tmp.path().join("home/kept-files").join(&up);
        let kept = std::fs::read_dir(kept).unwrap().next().unwrap().unwrap();
        assert_eq!(read(kept.path().join("lock")).unwrap(), b"by the check\n");
    }

    #[tokio::test]
    async fn line_ends_that_git_would_change_are_not_in_the_way() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        commit_file(&ws, "win.txt", "one\r\ntwo\r\n");
        // By name: `git add .` would change the file's line ends in the commit.
        std::fs::write(ws.join(".gitattributes"), "*.txt text\n").unwrap();
        sh_git(&ws, &["add", ".gitattributes"]);
        sh_git(&ws, &["commit", "-q", "-m", "attributes"]);
        let up = create(&f.store, json!({"title": "up"})).id;
        let at = f.wt.ensure(&up).await.unwrap().path;
        let at = Path::new(&at);
        let kid = create(&f.store, json!({"title": "kid", "parentId": up})).id;
        let kid = f.wt.ensure(&kid).await.unwrap();
        commit_file(Path::new(&kid.path), "win.txt", "ONE\r\ntwo\r\n");
        // As if written some time ago: git trusts no note about a file of this very second.
        let win = File::options()
            .write(true)
            .open(at.join("win.txt"))
            .unwrap();
        win.set_modified(SystemTime::now() - Duration::from_secs(9))
            .unwrap();
        assert_eq!(f.wt.dirty_files(at).await.unwrap(), ["win.txt"]);
        let refused = f.wt.merge_child(&up, at, &kid.branch).await.unwrap();
        assert!(refused.is_none(), "{refused:?}");
        assert!(read(at.join("win.txt")).unwrap().starts_with(b"ONE"));
        assert!(!f.tmp.path().join("home/kept-files").exists());
    }

    /// Both agents' `git add` changed the line ends of the whole file; one line was edited by each.
    #[tokio::test]
    async fn new_line_ends_on_both_sides_do_not_conflict() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        commit_file(&ws, "win.txt", "1\r\n2\r\n3\r\n4\r\n5\r\n");
        std::fs::write(ws.join(".gitattributes"), "*.txt text\n").unwrap();
        sh_git(&ws, &["add", ".gitattributes"]);
        sh_git(&ws, &["commit", "-q", "-m", "attributes"]);
        let up = create(&f.store, json!({"title": "up"})).id;
        let at = f.wt.ensure(&up).await.unwrap().path;
        let at = Path::new(&at);
        let kid = create(&f.store, json!({"title": "kid", "parentId": up})).id;
        let kid = f.wt.ensure(&kid).await.unwrap();
        commit_file(at, "win.txt", "one\r\n2\r\n3\r\n4\r\n5\r\n");
        commit_file(
            Path::new(&kid.path),
            "win.txt",
            "1\r\n2\r\n3\r\n4\r\nfive\r\n",
        );
        let refused = f.wt.merge_child(&up, at, &kid.branch).await.unwrap();
        assert!(refused.is_none(), "{refused:?}");
        assert_eq!(read(at.join("win.txt")).unwrap(), b"one\n2\n3\n4\nfive\n");
    }

    #[tokio::test]
    async fn a_task_takes_in_unsigned_work_whatever_the_person_asks_for_their_own_branch() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        sh_git(&ws, &["config", "merge.verifySignatures", "true"]);
        let up = create(&f.store, json!({"title": "up"})).id;
        let at = f.wt.ensure(&up).await.unwrap().path;
        let kid = create(&f.store, json!({"title": "kid", "parentId": up})).id;
        let kid = f.wt.ensure(&kid).await.unwrap();
        commit_file(Path::new(&kid.path), "new", "1\n");
        let refused = f.wt.merge_child(&up, Path::new(&at), &kid.branch).await;
        let refused = refused.unwrap();
        assert!(refused.is_none(), "{refused:?}");
    }

    #[tokio::test]
    async fn what_came_after_the_check_stays() {
        let f = fx();
        let (up, at, branch) = left_there(&f, true).await;
        let at = Path::new(&at);
        assert!(f.wt.merge_child(&up, at, &branch).await.unwrap().is_some());
        assert_eq!(read(at.join("lock")).unwrap(), b"by the check\n");
        assert_eq!(read(at.join("report")).unwrap(), b"by the check\n");
        assert_eq!(
            sh_git(at, &["log", "--format=%s", "-1"]).trim(),
            "edit lock"
        );
    }
}

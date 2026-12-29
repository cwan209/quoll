//! Agents run what works only once at a time under `capi turn <name>`, one after the other. A check
//! did not ask whose turn it was: it met the same container or port, failed, and good work went back
//! to its worker (exploratory 217, 12/29). It does not wait for every turn, since most checks collide
//! with nothing: one that failed while an agent had the turn takes the next one and runs again. A
//! command that was the last to have the turn is known to need it, and waits before it runs: begun
//! beside an agent's test it made that one fail.
//!
//! The files are those of `captain-cli/src/local/turn.rs`.

use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const LOOK_EVERY: Duration = Duration::from_millis(500);
/// As long as an agent waits.
const PATIENCE: Duration = Duration::from_secs(60 * 60);

/// The turn at one name, as seen when a command began.
#[derive(Debug)]
pub(super) struct Turn {
    file: PathBuf,
    held: bool,
    /// The command that had it last.
    last: String,
    began: SystemTime,
}

/// Given back when dropped.
#[derive(Debug)]
pub(super) struct Taken(#[expect(dead_code, reason = "held for its lock")] File);

/// A place in the line, held by the lock on its file.
#[derive(Debug)]
struct Place {
    file: PathBuf,
    _lock: File,
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
    }
}

fn is_locked(file: &Path) -> bool {
    File::open(file).is_ok_and(|f| f.try_lock().is_err())
}

impl Place {
    fn take(turn: &Path) -> std::io::Result<Self> {
        let name = turn.file_name().unwrap_or_default().to_string_lossy();
        let line = turn.with_file_name(format!(".{name}.line"));
        fs::create_dir_all(&line)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let own = format!("{:030}-{}", now.as_nanos(), std::process::id());
        // Under its name only once it is locked: unlocked it would count as left behind.
        let unready = line.join(format!(".{own}"));
        let lock = File::create(&unready)?;
        lock.lock()?;
        let file = line.join(own);
        fs::rename(&unready, &file)?;
        Ok(Self { file, _lock: lock })
    }

    fn is_first(&self) -> bool {
        let line = self.file.parent().and_then(|d| fs::read_dir(d).ok());
        let mut earlier = line.into_iter().flatten().flatten().map(|e| e.path());
        !earlier.any(|p| {
            let hidden = p
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'));
            !hidden && p < self.file && is_locked(&p)
        })
    }
}

impl Turn {
    pub(super) fn look(home: &Path, name: &str) -> Self {
        let file = home.join("turns").join(name);
        Self {
            held: is_locked(&file),
            last: fs::read_to_string(&file).unwrap_or_default(),
            began: SystemTime::now(),
            file,
        }
    }

    /// Whether somebody had the turn since: whoever takes it writes into its file.
    fn was_held(&self) -> bool {
        let written = fs::metadata(&self.file).and_then(|m| m.modified());
        self.held || written.is_ok_and(|at| at >= self.began)
    }

    /// The next turn, if `command` is known to need one.
    pub(super) async fn first(&self, command: &str, cwd: &Path) -> Option<Taken> {
        // By itself, or behind `sh -c`: "`sh -c make test` in /…".
        let known = [format!("`{command}`"), format!(" {command}`")];
        if command.is_empty() || !known.iter().any(|k| self.last.contains(k)) {
            return None;
        }
        self.take(command, cwd).await
    }

    /// The next turn, if somebody had it while `command` ran.
    pub(super) async fn next(&self, command: &str, cwd: &Path) -> Option<Taken> {
        if !self.was_held() {
            return None;
        }
        tracing::info!(turn = %self.file.display(), "a check failed beside an agent whose turn it was");
        self.take(command, cwd).await
    }

    async fn take(&self, command: &str, cwd: &Path) -> Option<Taken> {
        let place = Place::take(&self.file).ok()?;
        let since = Instant::now();
        while since.elapsed() < PATIENCE {
            if place.is_first() {
                let mut file = File::options().write(true).open(&self.file).ok()?;
                if file.try_lock().is_ok() {
                    // Only for the message to those who wait.
                    let _ = file
                        .set_len(0)
                        .and_then(|()| writeln!(file, "\n`{command}` in {}", cwd.display()));
                    return Some(Taken(file));
                }
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_a_command_that_met_a_turn_takes_the_next_one() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("turns")).unwrap();
        let file = d.path().join("turns/app");
        let next = async |t: &Turn| t.next("make", d.path()).await.is_some();
        assert!(!next(&Turn::look(d.path(), "app")).await, "nobody ever");

        let agent = File::create(&file).unwrap();
        agent.lock().unwrap();
        let met = Turn::look(d.path(), "app");
        let took = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            drop(agent);
        };
        assert!(tokio::join!(next(&met), took).0);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!next(&Turn::look(d.path(), "app")).await, "long over");
        // The check had it last, so it needs it.
        let known = Turn::look(d.path(), "app");
        assert!(known.first("make", d.path()).await.is_some());
        assert!(known.first("make lint", d.path()).await.is_none());
        assert!(known.first("mak", d.path()).await.is_none());
        let line = d.path().join("turns/.app.line");
        assert_eq!(fs::read_dir(line).unwrap().count(), 0);
    }
}

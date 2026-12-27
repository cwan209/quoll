//! The end of a check that an agent left running in the background. No hook tells it, so the
//! session log is watched until it does. Without this a verifier ran a twelve-minute suite again
//! that had just passed on the same files (real Claude, 12/27).

use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::time::Duration;

use captain_adapters::{BackgroundEnd, CheckCall};
use captain_core::Run;

use super::Runs;
use crate::run_control::CheckSeen;

/// The agent needs longer than this to hand over the task once it reads the end.
const EVERY: Duration = Duration::from_secs(1);
/// The last lines of a test run say how it went.
const TAIL: u64 = 16 * 1024;

/// What the command printed last. `path` comes from the session log, which the agent can write to:
/// only a plain file where Claude keeps such output is read.
fn printed(path: &Path) -> Option<String> {
    let kept = path.extension().is_some_and(|e| e == "output")
        && path.parent()?.file_name()? == "tasks"
        && std::fs::symlink_metadata(path).ok()?.is_file();
    if !kept {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let from = file.metadata().ok()?.len().saturating_sub(TAIL);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// How much of `log` is whole lines: the last one may still be being written.
fn whole_lines(log: &str) -> u64 {
    log.rfind('\n').map_or(0, |i| i as u64 + 1)
}

impl Runs {
    /// `call` of `run` is over and its command goes on.
    pub(super) fn await_check(&self, run: Run, call: CheckCall) {
        let me = self.me.clone();
        tokio::spawn(async move {
            let mut from = None;
            loop {
                let Some(runs) = me.upgrade() else { return };
                // It may have ended with the agent, and then nobody is told how.
                if runs.get(&run.id).map_or(true, |r| r.state.is_terminal()) {
                    return;
                }
                let Ok(adapter) = runs.adapter(&run.adapter) else {
                    return;
                };
                let (log, size) = runs.log_tail(&run, from).await;
                if let Some(end) = adapter.background_end(&log, &call.key) {
                    let BackgroundEnd::Exited { ok, output } = end else {
                        return;
                    };
                    let read = tokio::task::spawn_blocking(move || printed(&output?));
                    let output = read.await.ok().flatten().unwrap_or_default();
                    let call = call.ended(ok, output);
                    runs.rt.bus.emit(&CheckSeen { run, call });
                    return;
                }
                if !log.is_empty() {
                    let start = from.unwrap_or_else(|| size.saturating_sub(log.len() as u64));
                    from = Some(start + whole_lines(&log));
                }
                drop(runs);
                tokio::time::sleep(EVERY).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_claude_kept_of_a_command_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let tasks = dir.path().join("tasks");
        std::fs::create_dir(&tasks).unwrap();
        let path = tasks.join("b1.output");
        std::fs::write(&path, format!("{}\n41 passed\n", "x".repeat(20_000))).unwrap();
        let text = printed(&path).unwrap();
        assert!(text.ends_with("41 passed\n") && text.len() == 16 * 1024);

        let secret = dir.path().join("secret");
        std::fs::write(&secret, "key").unwrap();
        std::os::unix::fs::symlink(&secret, tasks.join("b2.output")).unwrap();
        assert_eq!(printed(&tasks.join("b2.output")), None);
        assert_eq!(printed(&secret), None);
    }

    #[test]
    fn a_line_half_written_is_read_again() {
        assert_eq!(whole_lines("{\"a\":1}\n{\"b\""), 8);
        assert_eq!(whole_lines("{\"b\""), 0);
    }
}

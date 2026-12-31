//! A command that a criterion names, and that the worker ran after its last change, needs no second run
//! (Luke 12/31: once is enough). Quoll records tests, linters and builds by itself (`proven.rs`); a run of
//! 12 minutes that was none of those was done again only because the verdict was refused (real Claude, 12/28).

use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use captain_core::{Run, Task};
use captain_protocol::CaptainError;

use super::{Verify, shown};
use crate::clock::ms_from_iso;
use crate::domains::report::commands_so_far;
use crate::domains::text::clip;

const LONGEST: usize = 300;

impl Verify {
    /// The commands the criteria of `task` name, as its worker ran them on the files now in `dir`.
    pub(super) async fn worker_ran(
        &self,
        task: &Task,
        dir: &Path,
    ) -> Result<Vec<String>, CaptainError> {
        Ok(match self.worker_of(&task.id)? {
            Some(worker) => self.ran_by(&worker, &task.acceptance, dir).await,
            None => Vec::new(),
        })
    }

    async fn ran_by(&self, worker: &Run, acceptance: &str, dir: &Path) -> Vec<String> {
        let wanted = shown::named(acceptance);
        if wanted.is_empty() {
            return Vec::new();
        }
        let Some(all) = commands_so_far(&self.rt, worker) else {
            return Vec::new();
        };
        let mut out: Vec<String> = Vec::new();
        for w in &wanted {
            // Its last run counts, however it ended.
            let last = all
                .iter()
                .rev()
                .find_map(|c| Some((c, shown::part_that_runs(&c.command, w)?)));
            let Some((ran, part)) = last.filter(|(c, _)| c.ok == Some(true)) else {
                continue;
            };
            // Without where its output goes: "npm run soak > out.log 2>".
            let words = part
                .split_whitespace()
                .take_while(|w| !w.starts_with(['>', '1', '2']) || !w.contains('>'));
            let part = words.collect::<Vec<_>>().join(" ");
            // The section names commands in backticks, one line each.
            if part.contains('`') || part.chars().count() > LONGEST || out.contains(&part) {
                continue;
            }
            let Some(ms) = ms_from_iso(&ran.start).and_then(|ms| u64::try_from(ms).ok()) else {
                continue;
            };
            let began = UNIX_EPOCH + Duration::from_millis(ms);
            if self.worktrees.untouched_since(dir, began).await {
                out.push(part);
            }
        }
        out
    }
}

/// For the verifier's brief, below what Quoll saw itself.
pub(super) fn lines(ran: &[String]) -> String {
    if ran.is_empty() {
        return String::new();
    }
    let all: Vec<String> = ran
        .iter()
        .map(|c| format!("- `{}`: run by the worker", clip(c, LONGEST)))
        .collect();
    format!(
        "\n\nThe worker ran these, which the criteria name, and no file has changed since. Once is enough: read how each ended in its evidence, or in the output or files that it left, and judge from that. Run one again only where neither shows the result.\n\n{}",
        all.join("\n")
    )
}

#[cfg(test)]
#[path = "by_worker_tests.rs"]
mod tests;

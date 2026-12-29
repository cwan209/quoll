//! A command that failed before the task touched anything. One red test on main failed the check of
//! every task, and each worker was told to mend it, with no word that it was none of theirs
//! (exploratory test, 12/29). So a failure is looked at once more on the commit the task began at.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use regex::Regex;
use tokio::sync::OnceCell;

use captain_core::Verdict;

use super::super::shell::{CommandResult, OUTPUT_TAIL, shell_command};
use super::Verify;
use crate::own_lock::lock;

const SAME: &str = "It fails the same way without this task's work";

/// What a command failed with, by the repository, the commit and the commands up to it. Kept as long
/// as the daemon runs: tasks that began at the same commit ask the same.
type Seen = HashMap<String, Arc<OnceCell<Option<Vec<String>>>>>;

#[derive(Debug, Default)]
pub(super) struct RedBefore(Mutex<Seen>);

/// More are not worth keeping: a new commit on main makes the old ones useless.
const KEPT: usize = 200;

impl RedBefore {
    fn cell(&self, key: String) -> Arc<OnceCell<Option<Vec<String>>>> {
        let mut seen = lock(&self.0);
        if seen.len() >= KEPT {
            seen.clear();
        }
        Arc::clone(seen.entry(key).or_default())
    }
}

static FAILS: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:fail(?:s|ed|ing|ures?)?|errors?|panicked|not ok)\b|(?-i:[a-z]Error\b)|[✗✘×✖]",
    )
    .ok()
});

/// What differs between two runs of the same tests: times, process ids, how many others passed.
static MOVES: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)
        \d+(?:\.\d+)?\s*(?:ms|s|secs?|seconds?|m)\b
        | \d+\s+(?:passed|passing|total|ignored|skipped|filtered\ out|measured)\b
        | \b\d{1,2}:\d{2}:\d{2}(?:\.\d+)?
        | 0x[0-9a-f]+
        | \(\d+\)
        | (?-x:not ok \d+)
        | ={2,} | \s+",
    )
    .ok()
});

/// The lines of `output` that say what failed, without what changes from run to run. Empty when it
/// says nothing of the kind: an exit code alone can have any cause.
fn failures(output: &str, at: &Path) -> Vec<String> {
    let (Some(fails), Some(moves)) = (FAILS.as_ref(), MOVES.as_ref()) else {
        return Vec::new();
    };
    // Its first line was cut.
    let cut = usize::from(output.len() >= OUTPUT_TAIL);
    let real = std::fs::canonicalize(at).unwrap_or_else(|_| at.to_path_buf());
    let mut out: Vec<String> = output
        .lines()
        .skip(cut)
        .filter(|l| fails.is_match(l))
        .map(|l| {
            let l = l.replace(&*real.to_string_lossy(), "");
            let l = l.replace(&*at.to_string_lossy(), "");
            let mark = |c: &regex::Captures<'_>| {
                let gap = c[0].trim().is_empty();
                if gap { " " } else { "~" }
            };
            moves.replace_all(l.trim(), mark).into_owned()
        })
        .collect();
    out.sort_unstable();
    out
}

/// Whether a failed check says that the work is not what failed.
pub(super) fn was_red_before(v: &Verdict) -> bool {
    v.summary.contains(SAME)
}

/// For the worker, in place of "fix this".
pub(super) const LEAVE_IT: &str = "Your work did not cause this. If your task asks you to mend it, do, then set the task to verify again. Otherwise change nothing for it and end your turn: whoever decides about it has been told, and you hear from them.";

impl Verify {
    /// Adds to the failed one of `results` that it failed before this task's work too.
    pub(super) async fn note_red_before(
        &self,
        task_id: &str,
        cwd: &Path,
        results: &mut [CommandResult],
        since: i64,
    ) {
        let Some(n) = results.iter().position(|r| !r.ok) else {
            return;
        };
        let now = failures(&results[n].output, cwd);
        if now.is_empty() {
            return;
        }
        let commands: Vec<String> = results[..=n].iter().map(|r| r.command.clone()).collect();
        let base = tokio::select! {
            b = self.red_at_base(task_id, cwd, &commands, &now) => b,
            () = self.dropped(task_id, since) => None,
        };
        self.worktrees.drop_copy(task_id).await;
        if let Some(base) = base {
            let short: String = base.chars().take(9).collect();
            let told = format!(
                "\n\n{SAME}: Quoll ran it on {short}, the commit the task started from, too."
            );
            results[n].output.push_str(&told);
        }
    }

    /// The commit the task's work starts from, if the last of `commands` fails there with `now` as
    /// well.
    async fn red_at_base(
        &self,
        task_id: &str,
        cwd: &Path,
        commands: &[String],
        now: &[String],
    ) -> Option<String> {
        let base = self.worktrees.own_work_of(task_id).await.ok()??.base;
        let changed = self.worktrees.differs_in(cwd, &base).await?;
        // Its own file is named: no need for minutes of tests to know whose fault it is.
        let own = |f: &String| {
            let name = f.rsplit('/').next().unwrap_or(f);
            now.iter().any(|l| l.contains(name))
        };
        if changed.is_empty() || changed.iter().any(own) {
            return None;
        }
        let key = format!("{base}\n{}", commands.join("\n"));
        let cell = self.red_before.cell(key);
        let before = cell
            .get_or_init(|| self.failures_at(task_id, &base, commands))
            .await;
        (before.as_deref() == Some(now)).then_some(base)
    }

    async fn failures_at(
        &self,
        task_id: &str,
        base: &str,
        commands: &[String],
    ) -> Option<Vec<String>> {
        let at = match self.worktrees.copy_at(task_id, base).await {
            Ok(at) => at,
            Err(e) => {
                tracing::warn!(task = task_id, error = %e, "no copy to run a failed command on");
                return None;
            }
        };
        let mut jail = self.jail(&at).await;
        if self.needs_own_server(&at).await {
            jail.env.entry("CI".into()).or_insert_with(|| "1".into());
        }
        let (last, first) = commands.split_last()?;
        for c in first {
            if !shell_command(c, &at, self.timeout, &jail).await.ok {
                return None;
            }
        }
        let ran = shell_command(last, &at, self.timeout, &jail).await;
        (!ran.ok).then(|| failures(&ran.output, &at))
    }
}

#[cfg(test)]
#[path = "red_before_tests.rs"]
mod tests;

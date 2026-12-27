//! A section of the verifier's brief listing files the worker left uncommitted (Luke 12/22: a
//! finished task still had some). Captain merges and ships commits only, while a verifier reads the
//! working directory: it could pass work that never leaves this worktree.

use std::path::Path;

use super::language::language_section;
use crate::domains::git::Worktrees;

const MAX_FILES: usize = 20;

/// What the brief says of the worktree's state beyond the criteria; empty when there is nothing.
pub async fn sections(wt: &Worktrees, task_id: &str, cwd: &str, base: &str) -> String {
    let made = wt.made_by_checks(Path::new(cwd)).await.unwrap_or_default();
    let all = [
        of_the_worker(wt, task_id, cwd, base).await,
        made_section(&made),
    ];
    let all: Vec<_> = all.into_iter().filter(|s| !s.is_empty()).collect();
    all.join("\n\n")
}

/// The part of [`sections`] that somebody has to look at.
pub async fn of_the_worker(wt: &Worktrees, task_id: &str, cwd: &str, base: &str) -> String {
    let dirty = wt
        .left_uncommitted(Path::new(cwd))
        .await
        .unwrap_or_default();
    [
        uncommitted_section(&dirty),
        language_section(wt, task_id, cwd, base).await,
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n")
}

fn list(files: &[String]) -> String {
    let mut lines: Vec<String> = files
        .iter()
        .take(MAX_FILES)
        .map(|f| format!("- {f}"))
        .collect();
    if files.len() > MAX_FILES {
        lines.push(format!("- and {} more", files.len() - MAX_FILES));
    }
    lines.join("\n")
}

fn made_section(files: &[String]) -> String {
    if files.is_empty() {
        return String::new();
    }
    format!(
        "## Changed by the checks\n\nThe check commands themselves changed or made these files, after the worker handed over:\n{}\n\nNobody has to commit them: do not count them against the work. They are not in the result either. Where a criterion depends on one, judge it as committed (`git show HEAD:<file>`).",
        list(files)
    )
}

fn uncommitted_section(files: &[String]) -> String {
    if files.is_empty() {
        return String::new();
    }
    format!(
        "## Not committed\n\nThe worker left these files uncommitted. Quoll merges only commits, so nothing in them reaches the result:\n{}\n\nJudge the work as if these changes were not there. A criterion that holds only because of them does not hold: say which file must be committed. If they are scratch files the result does not need, ignore them; they are no reason to lower the result. When the task itself asks to leave its changes uncommitted, that is not a fault either.",
        list(files)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_files_up_to_a_limit() {
        assert_eq!(uncommitted_section(&[]), "");
        let files: Vec<String> = (0..25).map(|i| format!("f{i}")).collect();
        let s = uncommitted_section(&files);
        assert!(s.contains("- f19\n- and 5 more\n"), "{s}");
    }
}

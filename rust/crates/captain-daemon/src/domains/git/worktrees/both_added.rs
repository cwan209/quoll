//! Two tasks that each add their entry at the same place of a changelog. Git calls that a conflict,
//! and each time an agent was started to keep both lines: six times for five small tasks (timed run
//! with real Claude, 12/28). Quoll keeps both itself. Anything else in conflict is an agent's.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use tempfile::NamedTempFile;

use super::Worktrees;
use crate::domains::proc::host_env;

/// A changelog by its usual names; a path that git's attributes would read as a pattern is none.
static CHANGELOG: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:[\w.-]+/)*(?:changelog|changes|history|news|release[_-]?notes)(?:\.(?:md|markdown|rst|txt|adoc))?$")
        .ok()
});

/// A heading, or the line that makes the one above it a heading.
static HEADING: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(?:#{1,6}\s|={1,6}\s|={3,}\s*$|-{3,}\s*$|~{3,}\s*$)").ok());

/// The lines that one side added to a file, or `None` when it did more than that.
fn only_added(diff: &str) -> Option<Vec<&str>> {
    let body = diff.split_once("\n@@ ")?.1;
    let mut added = Vec::new();
    for line in body.lines().skip(1) {
        match line.as_bytes().first() {
            Some(b'+') => added.push(line.get(1..)?),
            Some(b'@') => {}
            // A line taken away, or one side ends without a newline.
            _ => return None,
        }
    }
    Some(added)
}

fn headings(added: &[&str]) -> BTreeSet<String> {
    added
        .iter()
        .filter(|l| HEADING.as_ref().is_some_and(|h| h.is_match(l)))
        .map(|l| l.trim_end().to_owned())
        .collect()
}

impl Worktrees {
    /// Attributes for git (`core.attributesFile`) under which a merge of `other` into `ours` keeps
    /// the entries of both in `files`, all that is in conflict. `None`: one of them is no
    /// changelog, a side changed or removed lines there, or one began a section that the other does
    /// not know, a release for instance: the other's entry could end up in it.
    pub(super) async fn keeps_both(
        &self,
        repo: &Path,
        ours: &str,
        other: &str,
        files: &[String],
    ) -> Option<NamedTempFile> {
        let known = CHANGELOG.as_ref()?;
        if files.is_empty() || !files.iter().all(|f| known.is_match(f)) {
            return None;
        }
        let base = self.raw(repo, &["merge-base", ours, other]).await;
        let base = base.stdout.trim();
        if base.is_empty() {
            return None;
        }
        for file in files {
            let mut sections = Vec::new();
            for side in [ours, other] {
                let path = format!(":(top,literal){file}");
                let diff = [
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-color",
                    "-U0",
                ];
                let diff = [&diff[..], &[base, side, "--", &path]].concat();
                let diff = self.raw(repo, &diff).await;
                sections.push(headings(&only_added(&diff.stdout)?));
            }
            if sections.first() != sections.last() {
                return None;
            }
        }
        self.union_of(repo, files).await.ok()
    }

    /// The person's own attributes stay: this file takes the place of theirs for one merge.
    async fn union_of(&self, repo: &Path, files: &[String]) -> std::io::Result<NamedTempFile> {
        let mut out = NamedTempFile::new()?;
        let asked = ["config", "--get", "--path", "core.attributesFile"];
        let named = self.raw(repo, &asked).await.stdout;
        let theirs = match named.trim() {
            "" => {
                let env = self.git_options(repo).env.unwrap_or_else(host_env);
                let set = |k: &str| env.get(k).filter(|v| !v.is_empty()).map(PathBuf::from);
                set("XDG_CONFIG_HOME")
                    .or_else(|| set("HOME").map(|h| h.join(".config")))
                    .map(|c| c.join("git/attributes"))
            }
            path => Some(PathBuf::from(path)),
        };
        if let Some(own) = theirs.and_then(|p| std::fs::read(p).ok()) {
            out.write_all(&own)?;
        }
        for file in files {
            write!(out, "\n/{file} merge=union")?;
        }
        writeln!(out)?;
        out.flush()?;
        Ok(out)
    }
}

/// The `-c` value that makes git read `file`.
pub(super) fn attributes(file: &NamedTempFile) -> String {
    format!("core.attributesFile={}", file.path().display())
}

#[cfg(test)]
#[path = "both_added_tests.rs"]
mod tests;

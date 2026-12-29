//! Two subtasks that made `Notes.md` and `notes.md`. Git merges them without a word, and on a
//! Mac's disk they are one file: one overwrites the other in every checkout, the next status shows
//! a change nobody made, and the work never gets into the person's checkout (round 219). So where
//! the disk is like that, it is a conflict, and the one that came second gives its file another
//! name.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use captain_protocol::CaptainError;

use super::Worktrees;
use super::merge::Conflict;

/// How [`Conflict`]'s text begins for this one: git itself sees none.
pub const ONE_NAME: &str =
    "Only upper and lower case tell these names apart, so on this disk they are one file: ";

/// What the agent does before it merges `at`, which goes through without a conflict and leaves both.
#[must_use]
pub fn another_name(at: &str) -> String {
    format!(
        "Before any merge, look at the other file (`git show {at}:<its name>`). If both are meant to be the same file, give this branch's one exactly the other's name (`git mv`). If not, give it a name that differs in more than upper and lower case. Change what refers to it, and commit. Then run `git merge {at}`, and if files conflict, solve them so both sides' work survives, `git add` them and `git commit --no-edit`."
    )
}

impl Worktrees {
    /// The files `from` adds beside one that differs in case only, on a disk where both are one.
    pub(super) async fn one_name(
        &self,
        cwd: &Path,
        from: &str,
    ) -> Result<Option<Conflict>, CaptainError> {
        let blind = ["config", "--bool", "core.ignorecase"];
        if self.raw(cwd, &blind).await.stdout.trim() != "true" {
            return Ok(None);
        }
        let range = format!("HEAD...{from}");
        let changed = ["diff", "--no-renames", "--name-status", "-z", &range];
        let changed = self.g(cwd, &changed).await?;
        let mut parts = changed.split('\0');
        let (mut added, mut gone) = (Vec::new(), HashSet::new());
        while let (Some(how), Some(file)) = (parts.next(), parts.next()) {
            match how {
                "A" => added.push(file),
                "D" => {
                    gone.insert(file);
                }
                _ => {}
            }
        }
        if added.is_empty() {
            return Ok(None);
        }
        let there = ["ls-tree", "-r", "-z", "--name-only", "HEAD"];
        let there = self.g(cwd, &there).await?;
        let there: HashMap<String, &str> =
            there.split('\0').map(|f| (f.to_lowercase(), f)).collect();
        let twice: Vec<(&str, &str)> = added
            .into_iter()
            .filter_map(|f| Some((f, *there.get(&f.to_lowercase())?)))
            .filter(|(f, other)| f != other && !gone.contains(other))
            .collect();
        if twice.is_empty() {
            return Ok(None);
        }
        let pairs: Vec<String> = twice
            .iter()
            .map(|(f, other)| format!("{f} and {other}"))
            .collect();
        let files = twice.iter().map(|(f, _)| (*f).to_owned()).collect();
        Ok(Some((files, format!("{ONE_NAME}{}", pairs.join(", ")))))
    }
}

#[cfg(test)]
#[path = "one_name_tests.rs"]
mod tests;

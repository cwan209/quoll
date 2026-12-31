//! GitHub refuses a push for what is in its commits: something that looks like a secret, or a
//! message its rules do not allow. Only new commits help, so they go back to the task's agent; the
//! person got a page of git's output and a "Try again" that could not work (exploratory test,
//! 12/27). What an agent cannot change, like a rule about branch names, is said in one sentence.

use std::path::Path;

use captain_core::{RunRole, Task, TaskIntent};
use captain_protocol::CaptainError;

use super::ShipTrees;
use super::landing::STOP_WAIT;
use crate::domains::git::send_back::{SendBack, logged};
use crate::run_control::short_id;

/// How often the agent gets it before the person is asked.
const MAX_FIXES: usize = 2;
/// Starts the note of each time.
const BACK_NOTE: &str = "GitHub refused its commits:";

/// Around the rule on the card (`locked_out.rs` reads it).
pub(super) const BY_A_RULE: &str = "GitHub refuses it by a rule: ";
pub(super) const CHANGE_AT: &str = ". Change that at ";

/// What GitHub says about a push it refused.
#[derive(Debug, Default, PartialEq, Eq)]
struct Refused {
    /// "Example API Token in config.js:3"
    secrets: Vec<String>,
    /// Where the person can let one of them through.
    allow: Vec<String>,
    /// The other rules, in GitHub's words.
    rules: Vec<String>,
    /// The page with the repository's rules.
    page: Option<String>,
}

fn read(why: &str) -> Option<Refused> {
    let lines = why
        .lines()
        .map(|l| l.trim().trim_start_matches("remote:").trim());
    let mut out = Refused::default();
    if why.contains("GH007") {
        out.rules
            .push("Your push would publish a private email address".into());
        out.page = Some("https://github.com/settings/emails".into());
        return Some(out);
    }
    if !why.contains("GH013") {
        return None;
    }
    let mut kind = "";
    for line in lines {
        if line.starts_with('—') {
            kind = line.trim_matches(['—', ' ']);
        } else if let Some(path) = line.strip_prefix("path: ") {
            let found = format!("{kind} in {path}");
            if !out.secrets.contains(&found) {
                out.secrets.push(found);
            }
        } else if line.starts_with("https://") && line.contains("/unblock-secret/") {
            out.allow.push(line.to_owned());
        } else if let Some((_, page)) = line.split_once("all repository rules at ") {
            out.page = Some(page.to_owned());
        } else if let Some(rule) = line.strip_prefix("- ")
            && !["GITHUB PUSH", "Push cannot contain secrets", "commit: "]
                .iter()
                .any(|w| rule.starts_with(w))
        {
            out.rules.push(rule.trim_end_matches('.').to_owned());
        }
    }
    (!out.secrets.is_empty() || !out.rules.is_empty()).then_some(out)
}

impl Refused {
    /// Whether other commits with the same work would be taken.
    fn is_for_agent(&self) -> bool {
        self.rules.iter().all(|r| r.starts_with("Commit message"))
    }

    fn what(&self) -> String {
        let secrets = self.secrets.join(", ");
        let rules = self.rules.join("; ");
        match (self.secrets.is_empty(), self.rules.is_empty()) {
            (false, true) => format!("what looks like a secret: {secrets}"),
            (false, false) => format!("what looks like a secret: {secrets}; {rules}"),
            _ => rules,
        }
    }

    fn card(&self, branch: &str) -> String {
        let what = self.what();
        if self.secrets.is_empty() {
            let page = self.page.as_deref().unwrap_or("the repository's settings");
            return format!(
                "Could not push {branch} to origin: {BY_A_RULE}{what}{CHANGE_AT}{page}, then try again."
            );
        }
        format!(
            "Could not push {branch} to origin: GitHub found in its commits {what}. Nothing was published. If it is not a real one, allow it at {}, then try again. If it is, reopen the task and say where the work shall take it from.",
            self.allow.join(" and ")
        )
    }

    fn fix(&self) -> String {
        let mut out = String::new();
        if !self.secrets.is_empty() {
            out += "Take it out of every commit that has it: one more commit that deletes it is not enough. Have the code read it from where this repository gets its other secrets, else from an environment variable, and say in your evidence which one the person has to set. Do not hide it from the check by splitting or encoding it, and do not open GitHub's link that allows it: that is for the person. If it is made up (an example, test data), write one that does not look real. ";
        }
        if !self.rules.is_empty() {
            out += "Write the messages of your commits as the rule asks. ";
        }
        out + "The commits to rewrite are those that are on no remote yet: `git log HEAD --not --remotes`. Leave the others as they are, and never force a push."
    }
}

impl ShipTrees {
    /// Whether `why` is such a refusal; then its agent or the person was told.
    pub(super) async fn refused(
        &self,
        task: &Task,
        repo: &Path,
        branch: &str,
        why: &str,
    ) -> Result<bool, CaptainError> {
        if self.hook_refused(task, branch, why).await? {
            return Ok(true);
        }
        let Some(refused) = read(why) else {
            return Ok(false);
        };
        let now = self.store.query(|c| c.task_get(&task.id))?.task.task;
        if now.intent != TaskIntent::Done || now.archived_at.is_some() {
            return Ok(false);
        }
        tracing::info!(task = task.id, repo = %repo.display(), why, "GitHub refused a push");
        let mark = format!("note: {BACK_NOTE}");
        let tries = logged(&self.store, &task.id)?
            .iter()
            .filter(|t| t.starts_with(&mark))
            .count();
        let back = SendBack {
            rt: &self.rt,
            store: &self.store,
            stop_wait: STOP_WAIT,
        };
        // The commits of a tree are its subtasks', merged: no agent can write those anew.
        if refused.is_for_agent() && tries < MAX_FIXES && back.role(&now)? == RunRole::Worker {
            let what = refused.what();
            let log = format!(
                "{BACK_NOTE} {what}; sent back to its agent ({} of {MAX_FIXES})",
                tries + 1
            );
            let id = &now.id;
            let note = format!(
                "[capi] Task {} \"{}\" was done, but GitHub refuses to take {branch}: {what}. Nothing was published. The task is open again; mending this is your job. {} Then run the task's checks again, log evidence, and hand it over: `capi task set {id} --intent verify --expect-version <version from capi task get>`. Quoll pushes it when it is done.",
                short_id(id),
                now.title,
                refused.fix()
            );
            match back.send(&now, log, &note).await {
                Ok(_) => return Ok(true),
                Err(e) => {
                    tracing::warn!(task = task.id, error = %e, "could not send a task back to its agent");
                }
            }
        }
        self.not_sent(task, &refused.card(branch))?;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "refused_tests.rs"]
mod tests;

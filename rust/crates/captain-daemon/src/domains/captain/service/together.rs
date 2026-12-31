//! Small unrelated tasks of one message run side by side, and each is done by itself. The person gave
//! one message and wants one answer: six sessions side by side called them six times (12/28).

use std::collections::BTreeMap;
use std::path::Path;

use captain_core::{AskListParams, AskState, Core, TaskIntent, TaskPhase, TaskVerify};
use captain_protocol::CaptainError;

use super::Captain;
use super::done_news::Held;
use crate::domains::verify::in_flight::InFlightFile;

/// One that takes far longer than the rest does not keep the rest back.
const WAIT_MS: i64 = 10 * 60_000;

const FORGET_MS: i64 = 24 * 3_600_000;

/// Tasks that Quoll heard of before the others, to merge them, and was to say nothing about; when.
#[derive(Debug)]
pub(super) struct Unsaid(InFlightFile<i64>);

impl Unsaid {
    pub(super) fn new(home: &Path) -> Self {
        let file = InFlightFile::named(home, "captain-unsaid.json");
        file.load();
        Self(file)
    }

    fn add(&self, id: &str, now: i64) {
        self.0.update(|m| {
            m.retain(|_, at| now - *at < FORGET_MS);
            m.insert(id.to_owned(), now);
        });
    }

    fn has(&self, id: &str) -> bool {
        self.0.get(id).is_some()
    }

    fn over(&self, ids: &[String]) {
        if ids.iter().any(|id| self.has(id)) {
            self.0.update(|m| m.retain(|id, _| !ids.contains(id)));
        }
    }
}

/// News of such a task that could be told now.
#[derive(Debug)]
pub(super) struct Ready {
    pub id: String,
    pub held: Held,
    pub text: String,
    /// What stays held once it is told.
    pub then: Option<Held>,
}

/// Whether its news is still to come, and no card of its own stands before the person.
fn at_work(c: &Core, id: &str) -> Result<bool, CaptainError> {
    let task = c.task_row(id)?;
    if task.archived_at.is_some()
        || task.phase != TaskPhase::Approved
        || !matches!(task.intent, TaskIntent::Todo | TaskIntent::Verify)
    {
        return Ok(false);
    }
    let asked = c.ask_all(&AskListParams {
        task_id: Some(id.to_owned()),
        state: Some(AskState::Open),
        route_to: Some("user".into()),
        ..AskListParams::default()
    })?;
    Ok(asked.is_empty())
}

/// `before`: those done that Quoll heard of already, to merge them, and was to say nothing about.
fn one_message(news: &[Ready], late: &[String], before: &[String]) -> String {
    let lines: Vec<String> = news.iter().map(|r| format!("- {}", r.text)).collect();
    let late = if late.is_empty() {
        String::new()
    } else {
        format!(
            "\nStill being worked on, you hear of it apart: {}.",
            late.join(", ")
        )
    };
    let before = if before.is_empty() {
        String::new()
    } else {
        format!(
            "\nDone before them, and to be told in the same message: {}.",
            before.join(", ")
        )
    };
    format!(
        "Tasks from one message of the person's are done:\n{}{before}{late}\nTell the person of all of them in one single message: one short line for each, at most one thing shown for all, and what none of them did although it was asked or is the custom of the repository.",
        lines.join("\n")
    )
}

impl Captain {
    /// The small tasks made from the same message as `task_id`; empty when it is no such task or the
    /// only one. One whose work is verified before it is done belongs to them as long as a leader did
    /// not split it: one of six touched permissions, and the person got two messages (12/28).
    pub(super) fn small_ones_with(&self, task_id: &str) -> Vec<String> {
        let found = self.store.query(|c| {
            let (mut out, mut marked) = (Vec::new(), false);
            for id in c.made_together(task_id)? {
                let t = c.task_row(&id)?;
                let by_tests = t.verify == Some(TaskVerify::Tests);
                marked |= by_tests && t.parent_id.is_none();
                if t.parent_id.is_none() && (by_tests || c.task_get(&id)?.task.child_count == 0) {
                    out.push(id);
                }
            }
            Ok(if marked { out } else { Vec::new() })
        });
        match found {
            Ok(all) if all.len() > 1 && all.iter().any(|t| t == task_id) => all,
            Ok(_) => Vec::new(),
            Err(e) => {
                tracing::warn!(task = task_id, error = %e, "tasks of one message not found");
                Vec::new()
            }
        }
    }

    fn is_to_come(&self, id: &str) -> bool {
        let works = self.store.query(|c| at_work(c, id));
        works.unwrap_or(false) || self.waits_untold(id)
    }

    fn by_name(&self, id: &str) -> String {
        let title = self.store.query(|c| Ok(c.task_row(id)?.title));
        title.map_or_else(|_| id.to_owned(), |t| format!("\"{t}\""))
    }

    /// Those whose news is still to come, by name.
    fn still_to_come<'a>(&self, ids: impl Iterator<Item = &'a String>) -> Vec<String> {
        ids.filter(|id| self.is_to_come(id))
            .map(|id| self.by_name(id))
            .collect()
    }

    /// Quoll heard of `id`, to merge its PR: the summary of the others has it too.
    pub(super) fn told_beside(&self, id: &str, held: &Held) {
        if held.with().iter().any(|t| t != id && self.is_to_come(t)) {
            self.unsaid.add(id, self.rt.clock.now_ms());
        } else {
            self.unsaid.over(held.with());
        }
    }

    /// For one whose PR is to be merged now, which does not wait for the others.
    pub(super) fn beside_the_merge(&self, id: &str, held: &Held) -> String {
        let late = self.still_to_come(held.with().iter().filter(|t| *t != id));
        if held.with().is_empty() {
            String::new()
        } else if late.is_empty() {
            "\nIt was the last one of its message: after the merge, tell the person of all of them in one single message, one short line for each.".into()
        } else {
            format!(
                "\nSay nothing to the person about it yet: {} of the same message are still to come, and they get one message about all.",
                late.join(", ")
            )
        }
    }

    pub(super) async fn tell_together(&self, ready: Vec<Ready>, now: i64) {
        let mut groups: BTreeMap<Vec<String>, Vec<Ready>> = BTreeMap::new();
        for r in ready {
            groups.entry(r.held.with().to_vec()).or_default().push(r);
        }
        for (all, news) in groups {
            let since = news.iter().map(|r| r.held.since_ms()).min().unwrap_or(now);
            let told = |id: &String| news.iter().any(|r| r.id == *id);
            let late = self.still_to_come(all.iter().filter(|id| !told(id)));
            if !late.is_empty() && now - since < WAIT_MS {
                continue;
            }
            let before = all.iter().filter(|id| !told(id) && self.unsaid.has(id));
            let before: Vec<String> = before.map(|id| self.by_name(id)).collect();
            let text = match news.as_slice() {
                [only] if late.is_empty() && before.is_empty() => only.text.clone(),
                _ => one_message(&news, &late, &before),
            };
            if self
                .tell_kept(&text, &self.unread_lists(&text), since)
                .await
            {
                self.unsaid.over(&all);
                for r in news {
                    self.was_told(r.id, &r.held, r.then);
                }
            }
        }
    }
}

//! `captain.mergeWhenDone` (1.88): the chat agent says for which task the person's "merge it when it is
//! done" was, in their words, before it promises anything. The daemon keeps it; whether they said it is Quoll's to
//! judge. What the merge still waits for when the task is done is `pr_when_done.rs`.

use std::collections::HashMap;
use std::path::Path;

use captain_core::TaskIntent;
use captain_protocol::{CaptainError, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Captain;
use super::pr::squeezed;
use super::pr_when_done::root_of;
use crate::clock::iso_from_ms;
use crate::domains::verify::in_flight::InFlightFile;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeWhenDone {
    pub task_id: String,
    #[serde(default)]
    pub words: Option<String>,
    #[serde(default)]
    pub off: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Kept {
    pub words: String,
    /// The message or card that has them.
    pub source: String,
    /// When they said it, or when it was called off.
    pub at: String,
    pub off: bool,
}

/// What was promised, by top task.
#[derive(Debug)]
pub(super) struct Promises(InFlightFile<Kept>);

impl Promises {
    pub(super) fn new(home: &Path) -> Self {
        let file = InFlightFile::named(home, "captain-merge-when-done.json");
        file.load();
        Self(file)
    }

    pub(super) fn all(&self) -> HashMap<String, Kept> {
        self.0.all()
    }

    fn keep(&self, root: &str, kept: Kept) {
        self.0.update(|m| {
            m.insert(root.to_owned(), kept);
        });
    }
}

fn no(why: &str) -> CaptainError {
    CaptainError::new(ErrorCode::Forbidden, why.to_owned())
}

impl Captain {
    pub fn merge_when_done(
        &self,
        caller: Option<&str>,
        p: &MergeWhenDone,
    ) -> Result<Value, CaptainError> {
        self.itself(caller, "only Quoll keeps this")?;
        let promised = self.merge_promises.all();
        let (root, kept, said) = self.kept(p, &promised)?;
        let on = !kept.off;
        self.merge_promises.keep(&root, kept);
        // Its news came before the words did.
        let now = if on {
            self.to_merge(&root)?
        } else {
            String::new()
        };
        Ok(json!({ "taskId": root, "on": on, "said": format!("{said}{now}") }))
    }

    fn kept(
        &self,
        p: &MergeWhenDone,
        promised: &HashMap<String, Kept>,
    ) -> Result<(String, Kept, &'static str), CaptainError> {
        let root = self.store.query(|c| {
            let task = c.task_get(&p.task_id)?.task.task;
            let all = c.task_nodes()?;
            let nodes = all.values().map(|n| (n.task.id.as_str(), n)).collect();
            Ok(root_of(&nodes, &task.id).cloned().unwrap_or(task))
        })?;
        if root.intent == TaskIntent::Cancelled || root.archived_at.is_some() {
            return Err(no("Not kept: this task is cancelled or archived"));
        }
        if p.off {
            let kept = Kept {
                words: String::new(),
                source: String::new(),
                at: iso_from_ms(self.rt.clock.now_ms()),
                off: true,
            };
            return Ok((root.id, kept, "Off: a card asks them when it is done."));
        }
        let Some(words) = p.words.as_deref().filter(|w| !w.trim().is_empty()) else {
            // `--not-about` alone, of clients from before 1.115: what they wrote since is Quoll's to judge.
            let Some(before) = promised.get(&root.id).filter(|k| !k.off) else {
                return Err(no("nothing was kept for this task: use --words first"));
            };
            return Ok((root.id, before.clone(), "Kept."));
        };
        let given = self.rests_on(words)?;
        let kept = Kept {
            words: squeezed(words),
            source: given.source,
            at: iso_from_ms(given.at),
            off: false,
        };
        Ok((
            root.id,
            kept,
            "Kept, for this task only: you may tell the person that it is merged by itself once it is checked, its checks are green and nothing conflicts. When they want it held, in whatever words, run this with --off.",
        ))
    }
}

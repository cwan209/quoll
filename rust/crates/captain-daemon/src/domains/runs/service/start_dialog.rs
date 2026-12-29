//! Claude asks about a repository's own files before it starts: a new MCP server, a CLAUDE.md that
//! imports from outside. It keeps the answer for the repository, but an agent already at the question
//! goes on asking (real Claude 2.1.358, 12/29): of tasks started together each had a card and wanted
//! the same answer in its own terminal. One is asked for all, and the others start again after it.

use std::collections::HashMap;

use captain_adapters::pick;
use captain_core::{AskKind, Run, RunRole};
use captain_protocol::AskReason;

use super::early_exit::TOO_OLD;
use super::program_status::BLOCKED_IN_TERMINAL;
use super::{ANSWER_IN_TERMINAL, Runs, lock};
use crate::supervisor::StopOptions;

/// The file Captain itself writes for a run: only a Claude that does not know it finds fault there.
const OWN_SETTINGS: &str = "/claude-settings.json ";
const ANSWER_ONCE: &str =
    "Claude keeps the answer for this repository: later agents do not ask again.";
/// "Trust this repository? /w/shop" and its two rarer forms.
const TRUST: &str = "Trust ";
/// Real Claude 2.1.358 keeps only a Yes (12/29).
const YES_KEPT: &str = "Claude keeps a Yes for this repository: later agents do not ask again. After a No, every agent asks.";
/// After the name of a program that asks once for the whole computer (Gemini: signing in).
const ASKED_ONCE: &str = " keeps the answer: later agents do not ask again.";
const FIX_FILE: &str = "Every agent stops here until that file is fixed.";

/// The question an agent stands at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Question {
    /// Agents that share its answer have these alike.
    program: String,
    repo: String,
    asked: String,
}

impl Runs {
    /// Such a run says nothing by itself: the person heard of it after two minutes, and not what it
    /// was about (exploratory I95, 12/23).
    pub(super) fn ask_start_dialog(&self, run: &Run, asked: &str) {
        let question = Question {
            program: run.adapter.clone(),
            repo: self.repo_of(run),
            asked: asked.to_owned(),
        };
        let others = {
            let mut st = lock(&self.st);
            st.at_question.insert(run.id.clone(), question.clone());
            others_at(&st.at_question, &question, &run.id)
        };
        if others.iter().any(|id| self.has_question_card(id)) {
            tracing::info!(
                run_id = run.id,
                asked,
                "another agent's card asks this already"
            );
            return;
        }
        self.start_dialog_card(run, asked);
    }

    fn start_dialog_card(&self, run: &Run, asked: &str) {
        let once = if asked.contains(OWN_SETTINGS) {
            TOO_OLD.to_owned()
        } else if asked.starts_with("Settings ") {
            FIX_FILE.to_owned()
        } else if asked.starts_with(TRUST) {
            YES_KEPT.to_owned()
        } else {
            match pick::called(&run.adapter) {
                "Claude" => ANSWER_ONCE.to_owned(),
                other => format!("{other}{ASKED_ONCE}"),
            }
        };
        let body = format!(
            "{BLOCKED_IN_TERMINAL}, to answer it. It says: \"{asked}\" {ANSWER_IN_TERMINAL} {once}"
        );
        self.card(
            run,
            AskKind::Stuck,
            AskReason::BlockedInTerminal,
            body,
            Vec::new(),
        );
    }

    /// The question of `run_id` was answered: the others at it start again and find the answer.
    pub(super) fn question_answered(&self, run_id: &str) {
        if !lock(&self.st).at_question.contains_key(run_id) {
            return;
        }
        // Not every program says itself that it moved on.
        self.close_blocked_asks(run_id);
        for id in self.leave_question(run_id) {
            let Ok(run) = self.get(&id) else { continue };
            // The person is at it, or it is the chat, which nobody starts again from here.
            if run.taken_over || run.role == RunRole::Captain || run.state.is_terminal() {
                continue;
            }
            {
                let mut st = lock(&self.st);
                let Some(start) = st.requests.get(&id).cloned() else {
                    continue;
                };
                st.at_question.remove(&id);
                st.trust_retries.entry(id.clone()).or_insert(start);
            }
            tracing::info!(
                run_id = id,
                "its question was answered elsewhere: starting it again"
            );
            let Some(me) = self.me() else { return };
            tokio::spawn(async move {
                let how = StopOptions {
                    force: true,
                    ..StopOptions::default()
                };
                me.sup.stop(&id, how).await;
            });
        }
    }

    /// A run ended at its question, which nobody answered: another one that stands there asks it.
    pub(super) fn left_unanswered(&self, run_id: &str) {
        let others = self.leave_question(run_id);
        if others.iter().any(|id| self.has_question_card(id)) {
            return;
        }
        let next = others.iter().find_map(|id| self.get(id).ok());
        if let Some(run) = next.filter(|r| !r.state.is_terminal()) {
            let asked = lock(&self.st).at_question.get(&run.id).cloned();
            if let Some(q) = asked {
                self.start_dialog_card(&run, &q.asked);
            }
        }
    }

    /// Who else stands at the question that `run_id` stood at.
    fn leave_question(&self, run_id: &str) -> Vec<String> {
        let mut st = lock(&self.st);
        let Some(question) = st.at_question.remove(run_id) else {
            return Vec::new();
        };
        others_at(&st.at_question, &question, run_id)
    }

    fn has_question_card(&self, run_id: &str) -> bool {
        self.store
            .query(|c| c.ask_open_of_run(run_id))
            .is_ok_and(|open| {
                open.iter()
                    .any(|a| a.is_card(AskReason::BlockedInTerminal, BLOCKED_IN_TERMINAL))
            })
    }

    fn repo_of(&self, run: &Run) -> String {
        let record = run
            .task_id
            .as_deref()
            .and_then(|t| self.store.query(|c| c.worktree_for_task(t)).ok().flatten());
        record.map_or_else(|| run.cwd.clone(), |r| r.repo)
    }
}

fn others_at(all: &HashMap<String, Question>, question: &Question, run_id: &str) -> Vec<String> {
    let mut ids: Vec<String> = all
        .iter()
        .filter(|(id, q)| *q == question && id.as_str() != run_id)
        .map(|(id, _)| id.clone())
        .collect();
    ids.sort();
    ids
}

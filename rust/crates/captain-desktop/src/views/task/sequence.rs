//! Runs a menu action's calls one after another (stop the runs, then delete; reopen, then start):
//! the next call goes only after the one before succeeded. Platform-free: the page sends each
//! [`Sequence::next`] call through the store and feeds the answer back to [`Sequence::answer`].

use captain_protocol::CaptainError;

use super::menu::calls::Call;
use crate::views::plan::actions::lacking;
use crate::{t, tf};

/// What the page shows after an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Send [`Sequence::next`] now.
    More,
    /// All done: the last call's success notice (may be empty).
    Done(String),
    /// A call failed; the rest were not sent.
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct Sequence {
    calls: Vec<Call>,
    at: usize,
    /// The last non-empty success notice so far.
    notice: String,
}

impl Sequence {
    #[must_use]
    pub const fn new(calls: Vec<Call>) -> Self {
        Self {
            calls,
            at: 0,
            notice: String::new(),
        }
    }

    /// The call to send now, if any is left.
    #[must_use]
    pub fn next(&self) -> Option<&Call> {
        self.calls.get(self.at)
    }

    /// The answer to the call [`Sequence::next`] gave.
    pub fn answer(&mut self, result: Result<(), &CaptainError>) -> Step {
        let Some(call) = self.calls.get(self.at) else {
            return Step::Done(self.notice.clone());
        };
        let ok = match result {
            Ok(()) => true,
            Err(e) => call.tolerate.is_some_and(|t| e.body.message.contains(t)),
        };
        if !ok {
            self.at = self.calls.len();
            let e = result.err();
            let lacks = e
                .filter(|_| call.method == "plan.approve")
                .and_then(lacking);
            if let Some(said) = lacks {
                return Step::Failed(said);
            }
            let why = e.map_or_else(String::new, crate::views::problem::reason);
            return Step::Failed(failure(call, &why));
        }
        if !call.ok.is_empty() {
            self.notice.clone_from(&call.ok);
        }
        self.at += 1;
        if self.at < self.calls.len() {
            Step::More
        } else {
            Step::Done(self.notice.clone())
        }
    }
}

/// What to show until `calls` are answered, when that takes more than a moment: with nothing said
/// the click looked lost. A line that ends in `…` stays until the outcome replaces it.
#[must_use]
pub fn waiting(calls: &[Call]) -> Option<&'static str> {
    calls.iter().find_map(|c| {
        Some(match c.method {
            // Claude gets a few seconds to close by itself (Mac mini 12/22).
            "run.stop" => t!("正在停止…", "Stopping…"),
            // Installs the dependencies first (exploratory HS246).
            "run.start" => t!("正在启动…", "Starting…"),
            "task.mergePr" => t!("正在合并 PR…", "Merging the PR…"),
            "task.readyPr" => t!("正在标成可以 review…", "Marking it ready for review…"),
            _ => return None,
        })
    })
}

/// The failure in the person's words: what was being done, then the reason.
fn failure(call: &Call, why: &str) -> String {
    let what = match call.method {
        "run.stop" => t!("停不下运行", "Couldn't stop the run"),
        "run.send" => t!("消息没发出去", "Couldn't send the message"),
        "plan.approve" => t!("批准不了", "Couldn't approve"),
        "run.start" => t!("启动不了", "Couldn't start"),
        "task.update" => t!("改不了", "Couldn't change"),
        "task.delete" => t!("删不了", "Couldn't delete"),
        "task.archive" => t!("归档不了", "Couldn't archive"),
        "task.verify" => t!("验收开始不了", "Couldn't start verification"),
        "task.create" => t!("加不了子任务", "Couldn't add the subtask"),
        "task.move" => t!("移不了", "Couldn't move"),
        "task.addDep" | "task.removeDep" => t!("改不了依赖", "Couldn't change the dependency"),
        _ => t!("没做成", "Didn't work"),
    };
    tf!("{what}：{why}", "{what}: {why}")
}

#[cfg(test)]
mod tests;

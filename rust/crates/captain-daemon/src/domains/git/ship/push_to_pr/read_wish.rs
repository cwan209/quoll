//! "#50 进，over 首字母大写一下" asks for a change in #50 in words that no pattern knows, and whether it may go
//! there cost a card (real Claude, 12/29). A small model reads them, as it does for a merge. It only turns
//! a "no" into a yes, and only with words of the person's that it can point at.

use std::fmt::Write as _;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use captain_core::domains::tasks::TaskTreeParams;
use captain_core::{Core, Task, TaskIntent};
use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;

use crate::domains::lessons::asking::{Asked, ask, json};
use crate::domains::text::clip;
use crate::runtime::Runtime;

const SYSTEM: &str =
    "You check whether a person wanted a change in a pull request. You answer with JSON only.";
/// Measure a change of it: `wish_eval.py` in the project's files, `push-words/into-pr`. 58 made-up
/// questions, three times: no wrong yes, no needless card (12/29).
const RULES: &str = include_str!("read_wish.md");
const MODEL: &str = "sonnet";
const WITHIN: Duration = Duration::from_secs(60);
const MAX_COST_USD: f64 = 0.1;
const LONGEST: usize = 2000;
const PARTS: usize = 5;

#[derive(Debug, Deserialize)]
struct Answer {
    say: String,
    #[serde(default)]
    quote: String,
    #[serde(default)]
    why: String,
}

/// The last question and its answer: a finished task asks again before its commits go out.
#[derive(Debug, Default)]
pub(in crate::domains::git::ship) struct WishRead(Mutex<Option<(String, bool)>>);

fn bare(text: &str) -> String {
    text.split_whitespace().collect()
}

/// Whether `a` is a yes in the person's own words.
fn stands(a: &Answer, words: &[String]) -> bool {
    let quote = bare(&a.quote);
    a.say == "yes" && !quote.is_empty() && words.iter().any(|w| bare(w).contains(&quote))
}

/// What `task` changes, as Quoll wrote it down, with its parts: "检查 #63" had "删掉这两行" below it, and the model
/// saw only a check that changes nothing (real Claude, 12/29).
pub(super) fn told_change(c: &Core, task: &Task) -> Result<String, CaptainError> {
    let tree = c.task_tree(&TaskTreeParams {
        root_id: Some(task.id.clone()),
        ..TaskTreeParams::default()
    })?;
    let said = |t: &Task| clip(format!("{}\n{}", t.title, t.brief).trim(), LONGEST);
    let mut out = said(task);
    let all = tree.nodes.iter().map(|n| &n.task);
    let parts: Vec<_> = all
        .filter(|t| t.id != task.id && t.intent != TaskIntent::Cancelled)
        .collect();
    for t in parts.iter().take(PARTS) {
        let _ = write!(out, "\n\nA part of it: {}", said(t));
    }
    if parts.len() > PARTS {
        let _ = write!(
            out,
            "\n\nIt has {} more parts, not shown here.",
            parts.len() - PARTS
        );
    }
    Ok(out)
}

fn prompt(pr: &str, change: &str, words: &[String]) -> String {
    let inside = |t: &str| clip(t.trim(), LONGEST).replace('\n', "\n  ");
    // A line of the change that begins with "# " is no heading here.
    let change = change.replace('\n', "\n  ");
    let pr = clip(&pr.split_whitespace().collect::<Vec<_>>().join(" "), 200);
    let mut out =
        format!("{RULES}\n# The PR\n{pr}\n\n# The change\n{change}\n\n# What the person wrote\n");
    for w in words {
        let _ = writeln!(out, "PERSON: {}", inside(w));
    }
    out
}

impl WishRead {
    /// Whether the person's `words`, oldest first, want the `change` in the PR called `pr`.
    pub(super) async fn wants(
        &self,
        rt: &Runtime,
        pr: &str,
        change: &str,
        words: &[String],
    ) -> bool {
        if !rt.config.flag("CAPTAIN_MERGE_READER") {
            return false;
        }
        let prompt = prompt(pr, change, words);
        let kept = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, yes)) = kept().as_ref().filter(|(p, _)| *p == prompt) {
            return *yes;
        }
        match read(rt, prompt.clone()).await {
            Ok(a) => {
                let yes = stands(&a, words);
                tracing::info!(
                    pr,
                    say = a.say,
                    why = a.why,
                    quote = a.quote,
                    yes,
                    "a model read whether they want this change in the PR"
                );
                *kept() = Some((prompt, yes));
                yes
            }
            Err(e) => {
                tracing::warn!(pr, error = %e, "no model read the words for a change in a PR");
                false
            }
        }
    }
}

async fn read(rt: &Runtime, prompt: String) -> Result<Answer, CaptainError> {
    let failed = |why: &str| CaptainError::new(ErrorCode::Internal, why);
    let asked = Asked {
        system: SYSTEM,
        prompt,
        model: (rt.config.var("CAPTAIN_MERGE_READER_MODEL")).unwrap_or(MODEL),
        max_cost_usd: MAX_COST_USD,
        within: WITHIN,
        reads: None,
    };
    let answer = Box::pin(ask(rt, asked)).await;
    let answer = answer.map_err(|no| failed(&no.why))?;
    serde_json::from_str(json(&answer.text)).map_err(|_| failed("its answer cannot be read"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_yes_needs_words_of_theirs() {
        let words = [
            "#50 进，over 首字母大写一下".to_owned(),
            "辛苦了".to_owned(),
        ];
        let says = |say: &str, quote: &str| {
            let a = Answer {
                say: say.into(),
                quote: quote.into(),
                why: String::new(),
            };
            stands(&a, &words)
        };
        assert!(says("yes", "over 首字母大写一下"));
        assert!(!says("yes", "推到 #50"));
        assert!(!says("yes", " "));
        assert!(!says("no", "over 首字母大写一下"));
    }
}

//! The last check of big work, or where a mistake costs a lot (`careful.rs`), by two verifiers at the same
//! time: one goes through the criteria, one only makes things go wrong. One verifier that did both
//! found one fault a round, three rounds long, all of them there from the start; asked again on the
//! same commit it found none, twice, and one that only broke things found real ones four times out of
//! four (real Claude, 12/27). What both found is one verdict, so the repair hears of all at once.

use captain_core::{Task, Verdict, VerdictResult, VerdictStage};
use captain_protocol::CaptainError;

use super::added::Part;
use super::{Flight, Panel, RecordParams, Verify, brief, careful, told};
use crate::domains::git::worktrees::OwnWork;

/// What the verifiers of a check are told.
#[derive(Debug, Clone)]
pub(super) struct Briefs {
    pub judge: String,
    /// For one more verifier, who judges no criterion.
    pub breaks: Option<String>,
    /// Only a part is looked at, these in any case (mended.rs, added.rs).
    pub again: Option<Vec<String>>,
    /// The work changed nothing but text files.
    pub texts: bool,
    /// It looks only at a little that came after a pass (`not_a_little`).
    pub light: bool,
}

impl From<String> for Briefs {
    fn from(judge: String) -> Self {
        Self {
            judge,
            breaks: None,
            again: None,
            texts: false,
            light: false,
        }
    }
}

impl Briefs {
    /// The verifiers to start: model, brief, and whether it only makes things go wrong.
    pub(super) fn seats(&self, models: &[String]) -> Vec<(String, String, bool)> {
        let judges = models.iter().map(|m| (m, &self.judge, false));
        let breaks = models.first().zip(self.breaks.as_ref());
        judges
            .chain(breaks.map(|(m, b)| (m, b, true)))
            .map(|(m, b, breaks)| (m.clone(), b.clone(), breaks))
            .collect()
    }

    pub(super) fn each(self, f: impl Fn(&str) -> String) -> Self {
        Self {
            judge: f(&self.judge),
            breaks: self.breaks.as_deref().map(f),
            again: self.again,
            texts: self.texts,
            light: self.light,
        }
    }
}

const TASK: &str = "Another agent did this task in this directory (its git worktree, on the task's own branch). Another verifier goes through its acceptance criteria at the same time; you judge none of them. You look for what goes wrong when things do not go as planned: after you comes only the person. Do not change, create or commit any file in this directory: Quoll compares it before and after, and a verifier that changed it has its verdict thrown away.";

const REPORT: &str = "## Report\n\nDo not stop at the first fault: the repair hears of all of them at once, and another round costs as much as this one. Then run this command exactly once, by itself:\n\n`capi verdict record --result <pass|partial> --passed <1|0> --total 1 --summary '<summary>'`\n\npass with --passed 1 when everything held, partial with --passed 0 when there is a fault. The person reads the summary on a small card, so keep this shape, in the language the acceptance criteria are written in (`[fail]`, `Details:`, `Tried`, `held`, `fault` and `accepted` stay English):\n\n<what goes wrong: one sentence, at most 25 words>\n- [fail] <what goes wrong, in a few words>: <what happens then, one short sentence>\nDetails:\n- Tried <what you made go wrong>: <held | fault>, <what happened>\n\nA pass needs at least three `Tried` lines. One `- [fail]` line for each fault, the worst first, and none when everything held. What you could not try here is a line under Details, no fault. A command that is refused says nothing about the work. Always record a verdict before you stop, even an uncertain one.";

fn lines(summary: &str) -> (Vec<&str>, Vec<&str>, Vec<&str>) {
    let (mut head, mut marked, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    let mut details = false;
    for l in summary.lines().filter(|l| !l.trim().is_empty()) {
        let t = l.trim_start();
        if let Some(first) = t.strip_prefix("Details:").filter(|_| !details) {
            details = true;
            rest.extend(Some(first.trim()).filter(|f| !f.is_empty()));
        } else if details {
            rest.push(l);
        } else if t.starts_with("- [") {
            marked.push(l);
        } else if marked.is_empty() {
            head.push(l);
        } else {
            rest.push(l);
        }
    }
    (head, marked, rest)
}

/// One verdict of both. A fault counts as one criterion that does not hold, as in a check by one.
fn both(judge: &RecordParams, breaks: &RecordParams) -> RecordParams {
    let fault = breaks.result != VerdictResult::Pass;
    let (head, marked, rest) = lines(&judge.summary);
    let (its_head, its_marked, its_rest) = lines(&breaks.summary);
    let all_held = judge.result == VerdictResult::Pass;
    let mut out: Vec<&str> = Vec::new();
    // "All 13 criteria hold" is no headline for a check that found a fault.
    if fault {
        out.extend(&its_head);
    }
    if !(fault && all_held) {
        out.extend(&head);
    }
    if fault {
        out.extend(&its_marked);
    }
    out.extend(&marked);
    if !(rest.is_empty() && its_rest.is_empty()) {
        out.push("Details:");
        out.extend(&rest);
        out.extend(&its_rest);
    }
    let passed = match (judge.passed, judge.total) {
        (Some(p), Some(t)) if fault && p >= t => Some((t - 1).max(0)),
        (p, _) => p,
    };
    RecordParams {
        result: if fault && all_held {
            VerdictResult::Partial
        } else {
            judge.result
        },
        passed,
        total: judge.total,
        summary: out.join("\n"),
        task_id: None,
    }
}

/// What the first of the two said, kept until the other has answered: the task gets one verdict.
fn kept(task_id: &str, run_id: &str, p: &RecordParams, now: String) -> Verdict {
    Verdict {
        id: format!("v_{}", run_id.trim_start_matches("r_")),
        task_id: task_id.to_owned(),
        run_id: None,
        verifier_run_id: Some(run_id.to_owned()),
        stage: VerdictStage::Verifier,
        result: p.result,
        passed: p.passed,
        total: p.total,
        summary: p.summary.clone(),
        created_at: now,
    }
}

fn said(v: &Verdict) -> RecordParams {
    RecordParams {
        result: v.result,
        passed: v.passed,
        total: v.total,
        summary: v.summary.clone(),
        task_id: None,
    }
}

/// What becomes of a verdict that one of a check's verifiers records.
pub(super) enum Heard {
    /// The task's verdict.
    Whole(RecordParams),
    /// The other one of this panel is still at work.
    Kept(Verdict, u64),
}

impl Panel {
    /// The verdicts that count: with two halves the one made of both, or the only half there is.
    pub(super) fn counted(&self) -> Vec<Verdict> {
        self.runs
            .iter()
            .filter(|r| !self.silent.is_empty() || self.first.as_ref() != Some(*r))
            .filter_map(|r| self.verdicts.get(r).cloned())
            .collect()
    }
}

impl Verify {
    pub(super) fn only_breaks(&self, task_id: &str, run_id: &str) -> bool {
        matches!(self.lock().in_flight.get(task_id), Some(Flight::Panel(p))
            if p.breaker.as_deref() == Some(run_id))
    }

    pub(super) fn in_halves(&self, task_id: &str) -> bool {
        matches!(self.lock().in_flight.get(task_id), Some(Flight::Panel(p))
            if p.brief.breaks.is_some())
    }

    /// Joins what `run_id` says with what the other half said before.
    pub(super) fn hear(&self, task_id: &str, run_id: &str, p: RecordParams) -> Heard {
        let now = self.rt.clock.now_iso();
        let mut st = self.lock();
        let Some(Flight::Panel(panel)) = st.in_flight.get_mut(task_id) else {
            return Heard::Whole(p);
        };
        if panel.brief.breaks.is_none() {
            return Heard::Whole(p);
        }
        let breaks = panel.breaker.as_deref() == Some(run_id);
        let first = panel.first.as_ref().filter(|r| *r != run_id);
        if let Some(other) = first.and_then(|r| panel.verdicts.get(r)) {
            let other = said(other);
            return Heard::Whole(if breaks {
                both(&other, &p)
            } else {
                both(&p, &other)
            });
        }
        let v = kept(task_id, run_id, &p, now);
        panel.first = Some(run_id.to_owned());
        panel.verdicts.insert(run_id.to_owned(), v.clone());
        Heard::Kept(v, panel.id)
    }

    /// The other half could not start: this one is a check of its own, and what it may have said
    /// already is the task's verdict.
    pub(super) fn one_half(&self, task_id: &str, panel: u64) -> Result<(), CaptainError> {
        let held = {
            let mut st = self.lock();
            self.panel_mut(&mut st, task_id, panel).and_then(|p| {
                p.brief.breaks = None;
                let run = p.first.take()?;
                Some((p.verdicts.remove(&run)?, run))
            })
        };
        if let Some((v, run)) = held {
            self.write(task_id.to_owned(), run, said(&v))?;
        }
        Ok(())
    }

    /// For the verifier that only makes things go wrong; `None` where one verifier does it all.
    /// `alone`: nobody asked for certain verifiers side by side.
    pub(super) fn to_break(
        &self,
        task: &Task,
        own: Option<&OwnWork>,
        alone: bool,
        part: Option<&Part>,
    ) -> Result<Option<String>, CaptainError> {
        let (Some(own), true) = (own, alone) else {
            return Ok(None);
        };
        let Some(section) = self.what_to_break(task, part)? else {
            return Ok(None);
        };
        let (notes, task_brief, decided) = self.stored(&task.id)?;
        let base = &own.base;
        let how = format!(
            "## How to check\n\n- What changed: `git log --oneline {base}..HEAD`, `git diff {base}`. Read it for what the program can do, then use the program.\n{}\n{}",
            brief::running(),
            brief::PAGES
        );
        Ok(Some(
            [
                format!("# Make it go wrong: {}", task.title),
                TASK.to_owned(),
                format!("## The task as the worker got it\n\n{task_brief}"),
                told::section(&notes.person),
                decided,
                how,
                section,
                part.map_or_else(String::new, Part::to_break),
                REPORT.to_owned(),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        ))
    }

    fn what_to_break(
        &self,
        task: &Task,
        part: Option<&Part>,
    ) -> Result<Option<String>, CaptainError> {
        // With a part of its own to look at, more came than other work.
        if part.is_none() && self.only_took_in(task)? {
            return Ok(None);
        }
        self.store.query(|c| {
            let marked = careful::marked(c, task)?;
            Ok(if marked.is_empty() {
                careful::to_break_together(&careful::many_parts(c, task)?)
            } else {
                careful::to_break(task, &marked)
            })
        })
    }
}

#[cfg(test)]
#[path = "breaks_tests.rs"]
mod tests;

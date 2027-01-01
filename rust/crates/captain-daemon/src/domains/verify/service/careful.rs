//! The check of work where a mistake costs a lot: a task marked for a check of its own (files that can
//! be lost, private data, sign-in, money), and the last check of a tree that has one. It runs on a
//! stronger model, and passes only once it made things go wrong. The checks of a photo library ran on
//! the cheapest model and passed all; one locked file stopped a whole move, in 5 of 12 cases with no
//! way on or back, and no check had tried one (real Claude, 12/26).
//!
//! The last check of a big tree is such a one too, marked or not (Luke 12/28): of three features built
//! side by side nobody had marked one, haiku passed them after a single look, and three exports at
//! once stopped the program that sends the alarms.

use std::collections::HashSet;

use captain_core::{Core, Run, RunRole, Task, TaskIntent, TaskNode, TaskVerify, VerdictResult};
use captain_protocol::{CaptainError, ErrorCode};

use super::added::Part;
use super::only_answered::moved_after;
use super::{Flight, RecordParams, Verify, only_merged};
use crate::domains::git::worktrees::OwnWork;
use crate::domains::verify::careful_model;

/// The check of a sign-in took 22 seconds and only read the code (real Claude, 12/25).
const ALONE: &str = "## Why this task is checked by itself\n\nMost subtasks are finished by their tests. This one was marked because a mistake in it costs a lot, so reading the code and seeing its tests pass is not enough. Start it and try it the way it is meant to be used. Then make it go wrong on purpose.";

const WHOLE: &str = "## A mistake here costs a lot\n\nThis work can lose or show somebody's things. The parts below were marked for that, and at most tried alone. Try them once more in the finished program, the way the person meets them: make it go wrong on purpose, and see what the person is told and what they can still do.";

const LOCK: &str = if cfg!(target_os = "macos") {
    "a file locked in Finder (`chflags uchg`), a folder nobody may write to (`chmod a-w`)"
} else {
    "a file and a folder nobody may write to (`chmod a-w`)"
};

/// Fewer than these say little; more would make a small task's check dear.
const LEAST: usize = 3;
const TRIED: &str = "tried ";

/// So many subtasks make a tree a big one.
const MANY: usize = 3;

fn stands(n: &TaskNode) -> bool {
    n.task.intent != TaskIntent::Cancelled && n.task.archived_at.is_none()
}

/// The subtasks that somebody worked on under the main task `task`, when they are many and land
/// together; else none.
pub(super) fn many_parts(c: &Core, task: &Task) -> Result<Vec<Task>, CaptainError> {
    if task.parent_id.is_some() || task.no_repo {
        return Ok(Vec::new());
    }
    let nodes = c.task_nodes_around(&[&task.id])?;
    let kids = |id: &str| -> Vec<&TaskNode> {
        let below = |n: &&TaskNode| n.task.parent_id.as_deref() == Some(id) && stands(n);
        nodes.values().filter(below).collect()
    };
    let (mut out, mut open) = (Vec::new(), kids(&task.id));
    while let Some(n) = open.pop() {
        // Its own PR is out already, with a check of its own.
        if c.is_pr_unit(&n.task)? {
            continue;
        }
        let its = kids(&n.task.id);
        if its.is_empty() {
            out.push(n.task.clone());
        }
        open.extend(its);
    }
    out.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    Ok(if out.len() < MANY { Vec::new() } else { out })
}

/// What is marked at or below `task`: the reason for a careful check. Empty for any other.
pub(super) fn marked(c: &Core, task: &Task) -> Result<Vec<Task>, CaptainError> {
    let own = |t: &Task| t.verify == Some(TaskVerify::Own);
    let nodes = c.task_nodes_around(&[&task.id])?;
    let mut out: Vec<Task> = own(task).then(|| task.clone()).into_iter().collect();
    let mut above = vec![task.id.clone()];
    while let Some(id) = above.pop() {
        let mut kids: Vec<&TaskNode> = nodes
            .values()
            .filter(|n| n.task.parent_id.as_ref() == Some(&id))
            .filter(|n| stands(n))
            .collect();
        kids.sort_by(|a, b| a.task.created_at.cmp(&b.task.created_at));
        for n in kids {
            if own(&n.task) {
                out.push(n.task.clone());
            }
            above.push(n.task.id.clone());
        }
    }
    Ok(out)
}

/// Beside a verifier that goes through the criteria (`breaks.rs`).
const BESIDE: &str = "## A mistake here costs a lot\n\nThis work can lose or show somebody's things. The parts below were marked for that, and at most tried alone. Try them in the finished program, the way the person meets them: make it go wrong on purpose, and see what the person is told and what they can still do.";

/// The same for a big tree with nothing marked.
const TOGETHER: &str = "## Nobody tried these together\n\nThe parts below were built side by side, and most were finished by their own tests alone. Try them in the finished program, the way the person meets them: make it go wrong on purpose, above all where one part meets another, and see what the person is told and what they can still do.";

/// `alone`: this verifier has the criteria to go through as well. How long a try may take: five downloads of 51 s
/// each waited for one another, 7 minutes that found nothing; over 20 rows the same took 21 s (real Claude, 12/31).
fn how(alone: bool) -> String {
    let which = if alone {
        format!("Take the cases that fit this work, the worst first, and at least {LEAST}")
    } else {
        "Take the cases that fit this work, the worst first, and try each on every action the program has that it can happen to".to_owned()
    };
    let lines = if alone {
        format!(
            "Under Details write a line for each, at least {LEAST}, also when all criteria hold"
        )
    } else {
        "Under Details write a line for each".to_owned()
    };
    let counts = if alone {
        "record partial, one criterion less than the ones that hold, with a line"
    } else {
        "record partial, with a line"
    };
    format!(
        "{which}:\n\
- It moves, changes or deletes files or records: {LOCK}, a name that is taken, a file that changed or went away after it was listed, no room left, the program stopped half-way (stop only what you started). Put the bad one in the middle of several: the others after it must still get done. Try it on every way the program has: each of its actions, within one disk and to another one (a disk image does), in the folder it takes from and in the one it puts into. What holds on one way says nothing of the others.\n\
- It holds private data, or some may do more than others: ask for each address or command without signing in, as another person, and after access was taken away; look for what an error, a log or a link gives away.\n\
- It takes orders, money or a sign-in: the same thing sent twice, a wrong password many times, broken input, a date in the year 1 or 9999, a step that fails after another one is done.\n\
- Several people use it, or it runs beside another program: its heaviest action on a lot of data, five at once, while all the rest goes on, and then all five once more with the computer kept busy (one endless loop per core, ended by its pid). Two at once held where three stopped a program, and on a slow machine two did. Start it the way the repository deploys it, and the way its README starts it for development, when these differ: each has faults the other does not show. Is anything refused, lost or stopped, and does each program still run afterwards? Time the action once by itself first: where it takes more than 5 s, that is a line under Details, and the five go over so much less data that one takes about a second, as they wait for each other all the same.\n\
- What the plan or the code itself treats as special (a disk format it cannot fully write, a record without a date, an empty list, a name as long as real ones get): make that for real and go through the program with it, also next to ordinary ones.\n\n\
After each, go on and undo, too, where the program offers it, and look at the things themselves, not only at the message: is anything lost, overwritten, there twice or shown to somebody who may not see it? Does the person learn what is wrong? Can they go on, and can they go back? A test of the repository counts as one try only when you read what it does and saw it pass. Use made-up data only, under `$TMPDIR`, in a copy of any database, and nothing outside this computer; take the locks off again when you are done. A script you write with a heredoc ends with a word that starts no line in it (`PYEOF`, not `E`): otherwise the command is refused, whatever it does. Refused all the same: put it another way before you give the try up. No command runs longer than two minutes, the repository's own build and tests aside: give each request a limit (`curl --max-time 20`), and one that does not come back is a finding already.\n\n\
{lines} (`Tried`, `held`, `fault` and `accepted` stay English): `Tried <what you made go wrong>: <held | fault>, <what happened>`. It is a fault when something is lost, overwritten or shown to the wrong person, or when the person is stuck: one bad file stops all the others, or there is no way on or no way back. That counts although no criterion names it: {counts} `- [fail] <what goes wrong>: <what happens>`. A message that could be clearer is a note, no fault. What the person accepted in words quoted in this brief is `accepted`."
    )
}

fn below(task: &Task, marked: &[Task]) -> Vec<String> {
    let below = marked.iter().filter(|t| t.id != task.id);
    below.map(|t| format!("- {}", t.title)).collect()
}

/// For a verifier that does nothing else; `None` unless this is the check of a whole tree.
pub(super) fn to_break(task: &Task, marked: &[Task]) -> Option<String> {
    let below = below(task, marked);
    (!below.is_empty()).then(|| format!("{BESIDE}\n\n{}\n\n{}", below.join("\n"), how(false)))
}

pub(super) fn to_break_together(parts: &[Task]) -> Option<String> {
    let parts: Vec<String> = parts.iter().map(|t| format!("- {}", t.title)).collect();
    (!parts.is_empty()).then(|| format!("{TOGETHER}\n\n{}\n\n{}", parts.join("\n"), how(false)))
}

fn section(task: &Task, marked: &[Task]) -> String {
    let below = below(task, marked);
    match (marked.is_empty(), below.is_empty()) {
        (true, _) => String::new(),
        (false, true) => format!("{ALONE}\n\n{}", how(true)),
        (false, false) => format!("{WHOLE}\n\n{}\n\n{}", below.join("\n"), how(true)),
    }
}

/// The lines on what was tried, in lower case, each once.
fn tried(summary: &str) -> HashSet<String> {
    summary
        .lines()
        .map(|l| {
            l.replace(['`', '*'], "")
                .trim_start_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|l| l.starts_with(TRIED) && l.contains([':', '：']))
        .collect()
}

/// Whether the line says that it came out as `outcome`.
fn is(line: &str, outcome: &str) -> bool {
    line.split([':', '：']).skip(1).any(|rest| {
        rest.trim_start_matches(|c: char| !c.is_alphanumeric())
            .starts_with(outcome)
    })
}

/// Refuses a pass that tried too little, or found a fault.
fn check(p: &RecordParams) -> Result<(), CaptainError> {
    if p.result != VerdictResult::Pass {
        return Ok(());
    }
    let refused = |why: String, hint: &str| {
        Err(CaptainError::new(ErrorCode::Validation, why)
            .with_hint(format!("nothing was recorded: {hint}")))
    };
    let tried = tried(&p.summary);
    if tried.iter().any(|l| is(l, "fault")) {
        return refused(
            "something went wrong in a way that costs the person, so the task does not pass".into(),
            "record partial, one criterion less than the ones that hold, with a `- [fail] …` line that says what goes wrong and what happens then",
        );
    }
    // "Tried a locked file: the others stay behind" passed as one that held.
    let held = tried.iter().filter(|l| is(l, "held") || is(l, "accepted"));
    let held = held.count();
    if held < LEAST {
        return refused(
            format!(
                "this check is there to make things go wrong, and the summary names {held} of at least {LEAST} things this check made go wrong and saw held"
            ),
            "try them now, as your brief says (a locked file or a folder without write access, a stop half-way, somebody without permission, the same thing twice), look at what is left, and add a line `Tried <what you made go wrong>: <held | fault>, <what happened>` for each under Details (these words stay English)",
        );
    }
    Ok(())
}

impl Verify {
    /// For its brief; empty for any other check.
    pub(super) fn carefully(&self, task: &Task) -> Result<String, CaptainError> {
        if self.only_took_in(task)? {
            return Ok(String::new());
        }
        Ok(section(task, &self.store.query(|c| marked(c, task))?))
    }

    /// It passed, took in other work since, and is told to look at that alone.
    pub(super) fn only_took_in(&self, task: &Task) -> Result<bool, CaptainError> {
        let held = self
            .store
            .query(|c| only_merged::still_holds(c, &task.id))?;
        Ok(held.is_some())
    }

    pub(super) fn is_careful(&self, task: &Task) -> Result<bool, CaptainError> {
        Ok(!self.store.query(|c| marked(c, task))?.is_empty())
    }

    /// The model where nobody chose one.
    pub(super) fn own_choice(&self, task: &Task) -> Result<String, CaptainError> {
        let (marked, parts) = self
            .store
            .query(|c| Ok((marked(c, task)?, many_parts(c, task)?)))?;
        let last = !parts.is_empty() || marked.iter().any(|t| t.id != task.id);
        Ok(if last || !marked.is_empty() {
            careful_model(&self.rt.config, last)
        } else {
            self.model.clone()
        })
    }

    /// Why this check is not one of a little that came after a pass; `None` where it is: the usual model
    /// does that, and nobody else beside it. One small wish on a job of three parts cost 0.35 dollars
    /// instead of 0.01, on an old big one 1.68, and 1.75 on one that had a part where a mistake costs a
    /// lot, which had passed the day before (real Claude, 12/31 and 1/1).
    async fn not_a_little(
        &self,
        task: &Task,
        (own, path, part): (Option<&OwnWork>, &str, Option<&Part>),
    ) -> Result<Option<&'static str>, CaptainError> {
        const WHOLE: &str = "it is checked whole";
        const MARKED: &str = "a part where a mistake costs a lot is new";
        let (Some(own), false) = (own, task.verify == Some(TaskVerify::Own)) else {
            return Ok(Some(WHOLE));
        };
        match part {
            Some(Part::Added(a)) => self.store.query(|c| {
                for t in marked(c, task)? {
                    if moved_after(c, &t.id, a.since)? {
                        return Ok(Some(MARKED));
                    }
                }
                let mut new = 0;
                for t in many_parts(c, task)? {
                    new += usize::from(moved_after(c, &t.id, a.since)?);
                }
                Ok((new >= MANY).then_some("many parts are new, and nobody tried them together"))
            }),
            Some(Part::Repair(_)) => Ok(Some("it is a repair after a failed check")),
            None if self.is_careful(task)? => Ok(Some(WHOLE)),
            None => {
                let whole = self.only_merged(task, own, path).await?.is_empty();
                Ok(whole.then_some(WHOLE))
            }
        }
    }

    /// The models of a check, and whether it is one of a little. `ours`: nobody chose them.
    pub(super) async fn for_this_much(
        &self,
        task: &Task,
        work: (Option<&OwnWork>, &str, Option<&Part>),
        models: Vec<String>,
        ours: bool,
    ) -> Result<(Vec<String>, bool), CaptainError> {
        let strong = if ours {
            self.not_a_little(task, work).await?
        } else {
            Some("its verifiers were chosen")
        };
        let light = strong.is_none();
        let models = if light {
            vec![self.model.clone()]
        } else {
            models
        };
        let why = strong.unwrap_or("only a little came since it passed");
        tracing::info!(task = task.id, ?models, why, "a check starts");
        Ok((models, light))
    }

    pub(super) fn accounts_for_what_can_go_wrong(
        &self,
        task: &Task,
        run: &Run,
        p: &RecordParams,
    ) -> Result<(), CaptainError> {
        if self.in_halves(&task.id) {
            return if self.only_breaks(&task.id, &run.id) {
                check(p)
            } else {
                Ok(())
            };
        }
        if run.role != RunRole::Verifier || !self.is_careful(task)? || self.only_took_in(task)? {
            return Ok(());
        }
        if self.is_light(&task.id) {
            return Ok(());
        }
        check(p)
    }

    /// Whether the check under way is one of a little (`not_a_little`).
    fn is_light(&self, task_id: &str) -> bool {
        matches!(self.lock().in_flight.get(task_id), Some(Flight::Panel(p)) if p.brief.light)
    }
}

#[cfg(test)]
pub(super) const TRIES: &str = "all 1 criteria hold\nDetails:\n- Tried a locked file: held, the others moved\n- Tried a full disk: held, nothing moved\n- Tried a stop half-way: held, it went on";

#[cfg(test)]
#[path = "careful_tests.rs"]
mod tests;

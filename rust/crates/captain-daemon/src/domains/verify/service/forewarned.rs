//! What the worker of a task marked for a check of its own is told before it starts: how its work will
//! be tried (`careful.rs`). The part of a photo library that moves files was handed over with eight
//! faults, four of which the last check found; mending those took 40 of 114 minutes. Of two workers
//! told this, from the same commit, one left none behind and one two (real Claude, 12/27).

use captain_core::{Task, TaskVerify};

const SECTION: &str = "## How this work will be tried

A mistake in this task costs a lot, so after you an agent makes it go wrong on purpose, on every action the program has, and again on its undo. Build for it from the start: decide for each of these what happens to the rest, what the person sees and how they go on or back, before you write the code, and give each that fits a test.

- One bad thing in the middle of several good ones, in the same action: a file, a folder or a whole disk that is locked, gone, full, changed since it was listed, or of a kind the program treats as special. The others still get done, and can still be undone.
- Something that went away and may never come back: the person can give up on it, and nothing else waits for it.
- The program stopped half-way, and the same thing sent twice.
- A name that is taken, or as long as real ones get.
- Somebody without permission, where there is private data; what an error, a log or a link gives away.

Leave out what does not fit this task, and build nothing beyond this that the brief does not ask for. Where the brief or the plan decides one of these otherwise, that holds.";

/// For the brief of `task`'s worker.
pub(crate) fn section(task: &Task) -> Option<&'static str> {
    (task.verify == Some(TaskVerify::Own)).then_some(SECTION)
}

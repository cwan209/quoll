//! What comes first among the subtasks of one task, for the small headings between their rows. The
//! rows show what a task is made of, never what goes before what, so a plan whose first task is the
//! ground for all the others looked like a plain list (Luke 12/28).

use std::collections::{HashMap, HashSet};

use crate::store::model::{Data, Node};
use crate::views::task::rows::still_waits;
use crate::{t, tf};

/// The words over the first row of a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heading {
    Step {
        number: usize,
        /// Several tasks, none of which waits for another.
        together: bool,
    },
    /// Tasks that wait for none of the others and that none of them waits for.
    Apart,
}

impl Heading {
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Step {
                number,
                together: true,
            } => tf!("第 {number} 步 · 同时做", "Step {number} · side by side"),
            Self::Step { number, .. } => tf!("第 {number} 步", "Step {number}"),
            Self::Apart => t!("其他", "Others").to_owned(),
        }
    }
}

/// The headings over `kids`, the subtasks of one task in the order they are shown, by the id of the
/// row under each. Empty unless the rows really are steps: every task of a step waits for all of
/// the step before, and at least one step has several tasks. Anything looser would tell the person
/// an order that does not hold, and a plain chain would get a heading over each row.
#[must_use]
pub fn headings<'a>(d: &Data, kids: &[&'a Node]) -> HashMap<&'a str, Heading> {
    steps(d, kids).unwrap_or_default()
}

/// All that `n` still waits for is what the step before it ends with, so that the headings say it.
#[must_use]
pub fn told_by_headings(d: &Data, n: &Node) -> bool {
    let mut on = (d.deps.iter()).filter(|x| x.blocked_id == n.id && still_waits(d, x));
    let beside = |id: &str| d.node(id).is_some_and(|b| b.parent_id == n.parent_id);
    let mut some = false;
    on.all(|x| {
        some = true;
        x.until_merged != Some(true) && beside(&x.blocker_id)
    }) && some
}

fn steps<'a>(d: &Data, kids: &[&'a Node]) -> Option<HashMap<&'a str, Heading>> {
    let ids: HashSet<&str> = kids.iter().map(|n| n.id.as_str()).collect();
    let mut waits: HashMap<&str, HashSet<&str>> = HashMap::new();
    for x in &d.deps {
        let (first, then) = (x.blocker_id.as_str(), x.blocked_id.as_str());
        if ids.contains(first) && ids.contains(then) {
            waits.entry(then).or_default().insert(first);
        }
    }
    if waits.is_empty() {
        return None;
    }
    let mut steps: Vec<Vec<&'a str>> = vec![Vec::new()];
    let mut apart: Vec<&'a str> = Vec::new();
    for n in kids {
        let id = n.id.as_str();
        let on = waits.get(id);
        let after = |step: &[&str]| on.is_some_and(|on| step.iter().all(|s| on.contains(s)));
        let (last, before) = steps.split_last()?;
        if on.is_none() {
            match before {
                [] => steps.last_mut()?.push(id),
                _ => apart.push(id),
            }
            continue;
        }
        let beside = before.last().is_some_and(|b| after(b))
            && !last.iter().any(|s| on.is_some_and(|on| on.contains(s)));
        if beside {
            steps.last_mut()?.push(id);
        } else if !last.is_empty() && after(last) {
            steps.push(vec![id]);
        } else {
            return None;
        }
    }
    // One that others wait for further down has its place in no step.
    let known = |id: &str| steps.iter().flatten().any(|s| *s == id);
    let sound = waits.values().flatten().all(|on| known(on)) && in_order(&steps, &waits);
    if !sound || !steps.iter().any(|s| s.len() > 1) {
        return None;
    }
    let mut out: HashMap<&'a str, Heading> = (steps.iter().enumerate())
        .filter_map(|(i, step)| {
            let heading = Heading::Step {
                number: i + 1,
                together: step.len() > 1,
            };
            Some((*step.first()?, heading))
        })
        .collect();
    out.extend(apart.first().map(|id| (*id, Heading::Apart)));
    Some(out)
}

/// Nobody waits for a task of its own step or of a later one.
fn in_order(steps: &[Vec<&str>], waits: &HashMap<&str, HashSet<&str>>) -> bool {
    let step = |id: &str| steps.iter().position(|s| s.contains(&id));
    waits
        .iter()
        .all(|(then, on)| on.iter().all(|first| step(first) < step(then)))
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;

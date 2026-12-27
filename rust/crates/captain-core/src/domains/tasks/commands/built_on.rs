//! Whose work a task builds on. Its agent merges their branches into its own, so what is on that
//! branch does not say whose it is.

use std::collections::{HashMap, HashSet};

use crate::domains::tasks::rows::deps_in;
use crate::domains::tasks::scope::Scope;
use crate::domains::worktrees::worktrees_of;
use crate::error::OrInternal as _;
use crate::sql::query;
use crate::{Core, Result};

/// `id` and what `next` leads to from it, over and over.
fn reach<'a>(id: &'a str, next: impl Fn(&str) -> Vec<&'a str>) -> HashSet<&'a str> {
    let (mut seen, mut left) = (HashSet::new(), vec![id]);
    while let Some(id) = left.pop() {
        if seen.insert(id) {
            left.extend(next(id));
        }
    }
    seen
}

impl Core {
    /// The branches of the tasks that `id`, a part it is in or a task under it waits for, directly or
    /// through others. None of its own tree line: neither those above it nor those under it.
    pub fn branches_built_on(&self, id: &str) -> Result<Vec<String>> {
        let scope = Scope::of(&self.conn, id)?;
        let sql = format!("SELECT id, parent_id FROM tasks WHERE 1{}", scope.and("id"));
        let rows: Vec<(String, Option<String>)> = query(&self.conn, &sql, &scope.params(), |r| {
            Ok((r.get(0).or_internal()?, r.get(1).or_internal()?))
        })?;
        let deps = deps_in(&self.conn, &scope)?;
        let mut above: HashMap<&str, &str> = HashMap::new();
        let mut under: HashMap<&str, Vec<&str>> = HashMap::new();
        for (id, parent) in &rows {
            if let Some(parent) = parent {
                above.insert(id, parent);
                under.entry(parent).or_default().push(id);
            }
        }
        let mut first: HashMap<&str, Vec<&str>> = HashMap::new();
        for d in &deps {
            first.entry(&d.blocked_id).or_default().push(&d.blocker_id);
        }
        let ups = |id: &str| above.get(id).copied().into_iter().collect::<Vec<_>>();
        let downs = |id: &str| under.get(id).cloned().unwrap_or_default();
        let own: HashSet<&str> = reach(id, ups).union(&reach(id, downs)).copied().collect();
        // Those a task waits for by itself or through a part it is in.
        let waits = |id: &'_ str| -> Vec<&str> {
            let Some((id, _)) = rows.iter().find(|(r, _)| r == id) else {
                return Vec::new();
            };
            let parts = reach(id, ups).into_iter();
            parts
                .flat_map(|p| first.get(p).cloned().unwrap_or_default())
                .collect()
        };
        let mut found: HashSet<&str> = HashSet::new();
        let mut left: Vec<&str> = own.iter().flat_map(|id| waits(id)).collect();
        while let Some(id) = left.pop() {
            for t in reach(id, downs) {
                if !own.contains(t) && found.insert(t) {
                    left.extend(waits(t));
                }
            }
        }
        let found: Vec<String> = found.into_iter().map(str::to_owned).collect();
        let theirs = worktrees_of(&self.conn, &found)?;
        Ok(theirs.into_iter().map(|w| w.branch).collect())
    }
}

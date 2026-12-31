//! When the conflict of a finished task's PR goes back to its agent. PRs are often merged one after
//! the other, and each merge can bring the next conflict: agents were started in the middle of three
//! merges, and what they solved could be out of date a moment later (real Claude, 12/31). So a
//! conflict waits until no PR of its repository was merged for a while. One whose PR the person has
//! ordered to be merged waits for nothing.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;

use super::ShipTrees;
use super::outgrown::{Trouble, looks_after};
use crate::domains::captain::is_ordered;
use crate::domains::subscriptions::service::Observed;

/// Merges of one order came 21 to 36 s apart.
const QUIET_S: f64 = 45.0;
/// Where merges do not end, a conflict waits no longer than this many times as long.
const AT_MOST: i64 = 6;
const TICK_MS: i64 = 5_000;

/// When the last merge into a repository was heard of (clock ms), by the repository.
#[derive(Default)]
pub(super) struct Merges(Mutex<HashMap<String, i64>>);

impl Merges {
    fn last(&self, repo: &str) -> Option<i64> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(repo).copied()
    }
}

fn repo_of(o: &Observed) -> &str {
    o.item_key.split('#').next().unwrap_or_default()
}

fn is_conflict(o: &Observed) -> bool {
    Trouble::of(&o.change) == Some(Trouble::Conflict)
}

/// How long a conflict heard of at `began` still waits.
fn left(now: i64, began: i64, merged: Option<i64>, quiet: i64) -> i64 {
    let since = merged.map_or(began, |at| at.max(began));
    (since + quiet).min(began + AT_MOST * quiet) - now
}

/// Whether `all` has a later conflict of the PR that `o`, kept as `key`, is about.
fn has_newer(all: &HashMap<String, Value>, key: &str, o: &Observed) -> bool {
    let nth = |k: &str| k.parse::<u64>().unwrap_or(0);
    all.iter().any(|(k, event)| {
        nth(k) > nth(key)
            && Observed::of_event(event)
                .is_some_and(|n| n.item_key == o.item_key && is_conflict(&n))
    })
}

impl ShipTrees {
    pub(super) fn heard_merge(&self, o: &Observed) {
        let mut all = self.merges.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(repo_of(o).to_owned(), self.rt.clock.now_ms());
    }

    /// Waits until the news `o`, kept as `key`, is to be dealt with. `false`: not here. The next
    /// daemon does it, or later news of the same conflict.
    pub(super) async fn is_time_for(&self, key: &str, o: &Observed) -> bool {
        // An open task keeps its conflict for later by itself.
        if !is_conflict(o) || looks_after(&self.rt.config, &self.store, o).is_none() {
            return true;
        }
        #[allow(clippy::cast_possible_truncation)]
        let quiet = (self.rt.config.seconds("CAPTAIN_PR_QUIET_S", QUIET_S) * 1000.0) as i64;
        let began = self.rt.clock.now_ms();
        let mut advanced = self.rt.clock.advanced();
        loop {
            let now = self.rt.clock.now_ms();
            let wait = left(now, began, self.merges.last(repo_of(o)), quiet);
            if wait <= 0 || is_ordered(&[&o.item_key], &self.rt.config.home, now) {
                break;
            }
            let pause = Duration::from_millis(wait.min(TICK_MS).unsigned_abs());
            tokio::select! {
                () = self.rt.shutdown.cancelled() => return false,
                () = tokio::time::sleep(pause) => {}
                _ = advanced.changed() => {}
            }
        }
        if has_newer(&self.news.all(), key, o) {
            self.news.forget(key);
            return false;
        }
        true
    }
}

#[cfg(test)]
#[path = "quiet_tests.rs"]
mod tests;

//! PRs of finished tasks that stay in trouble with nobody on them. A source says each thing once:
//! CI that failed while the task was still open, or a conflict an older Quoll did nothing about,
//! was never news again, and the PR stood there red for good (Luke, 12/30). So each poll is also
//! looked at as a whole. Trouble that is still there a while later, and that nobody took up, is
//! dealt with as if it had just come.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError};

use captain_core::{Core, RunListParams, RunRole, Task};
use captain_protocol::CaptainError;

use super::mend_card::ran_for_person;
use super::outgrown::{BACK_NOTE, CONFLICTS, FROM, NEEDS_YOU, Trouble, looks_after};
use super::unanswered::{Back, last_back};
use super::{ShipTrees, is_offline};
use crate::domains::git::send_back::logged;
use crate::domains::sources::github_pr::{PrItem, diff};
use crate::domains::sources::known::Before;
use crate::domains::sources::service::SourcePolled;
use crate::domains::subscriptions::service::{ChangeView, Observed};
use crate::runtime::Phase;

/// How long trouble stands before it is taken for left: news of it is dealt with in that time.
const LEFT_AFTER_S: f64 = 60.0;
/// Of a commit, as notes have it.
const SHORT: usize = 12;
/// As the source's summary has it.
const SHORTER: usize = 7;

/// Since when trouble stands (clock ms), or `None` once it was dealt with here.
pub(super) type Standing = HashMap<String, Option<i64>>;

/// The conflicts and failed CI in the last poll of the source, as the news they once were.
fn in_trouble(c: &Core, source_id: &str) -> Result<Vec<Observed>, CaptainError> {
    let trouble = |kind: &str| matches!(kind, "pr.conflict" | "pr.ci_failed");
    let mut all = all_of(c, source_id)?;
    all.retain(|o| trouble(&o.change.kind));
    Ok(all)
}

/// The newest trouble of this kind that the PR at `url` is in, as the sources last saw it.
pub(super) fn standing(
    c: &Core,
    url: &str,
    trouble: Trouble,
) -> Result<Option<Observed>, CaptainError> {
    let mut found = None;
    for source in c.source_list()? {
        let all = all_of(c, &source.id)?;
        let is = |o: &Observed| o.url() == url && Trouble::of(&o.change) == Some(trouble);
        found = all.into_iter().rfind(is).or(found);
    }
    Ok(found)
}

/// All that the open PRs of the source would be news of, if nothing had been said yet.
fn all_of(c: &Core, source_id: &str) -> Result<Vec<Observed>, CaptainError> {
    let source = c.source_get(source_id)?;
    let mut out = Vec::new();
    for (key, it) in c.source_items(source_id)? {
        let Ok(pr) = serde_json::from_value::<PrItem>(it.snapshot) else {
            continue; // Another kind of source.
        };
        if pr.state != "OPEN" {
            continue;
        }
        let seen = Before {
            seen: true,
            ..Before::default()
        };
        for change in diff(&seen, &pr) {
            out.push(Observed {
                source_id: source_id.to_owned(),
                source: source.name.clone(),
                item_key: key.clone(),
                change: ChangeView {
                    kind: change.kind,
                    observation_key: change.observation_key,
                    summary: change.summary,
                    data: change.data,
                },
            });
        }
    }
    Ok(out)
}

fn sha_of(o: &Observed) -> &str {
    (o.change.data.get("sha").and_then(|s| s.as_str())).unwrap_or_default()
}

/// Whether CI failed again on the commit its agent left as it was. Nobody was asked while the checks
/// ran again (`unanswered`), and a second failure is no news to a source.
fn failed_again(log: &[String], trouble: Trouble, o: &Observed) -> bool {
    let left = |b: Back| b.kind == trouble.word() && sha_of(o).starts_with(&b.from);
    trouble == Trouble::Ci && (last_back(log).is_some_and(left) || ran_for_person(log, sha_of(o)))
}

/// Whether an agent got this trouble at this commit already, or the person was asked about it.
fn taken_up(log: &[String], trouble: Trouble, o: &Observed) -> bool {
    let sha = sha_of(o);
    let cut = |n: usize| sha.get(..n).unwrap_or(sha);
    let mark = format!("note: {BACK_NOTE} {}:", trouble.word());
    let from = format!("{FROM}{}", cut(SHORT));
    log.iter().any(|t| {
        // Written before the note said where the branch was: nobody can tell.
        let sent = t.starts_with(&mark) && (t.contains(&from) || !t.contains(FROM));
        let about = match trouble {
            Trouble::Conflict => t.contains(CONFLICTS),
            _ => t.contains(cut(SHORTER)),
        };
        sent || (t.contains(NEEDS_YOU) && t.contains(o.url()) && about)
    })
}

impl ShipTrees {
    pub(super) fn watch_left_standing(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let sub = self.rt.bus.on(move |p: &SourcePolled| {
            let Some(me) = weak.upgrade() else { return };
            let id = p.source_id.clone();
            tokio::spawn(async move {
                if let Err(e) = me.look_at_standing(&id).await {
                    tracing::warn!(source = id, error = %e, "could not look for PRs that are left in trouble");
                }
            });
        });
        *self
            .polled_sub
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(sub);
    }

    pub(super) async fn look_at_standing(&self, source_id: &str) -> Result<(), CaptainError> {
        if self.rt.phase() != Phase::Ready {
            return Ok(());
        }
        let found = self.store.query(|c| in_trouble(c, source_id))?;
        for (key, o) in self.left(source_id, found) {
            let (Some(trouble), Some(task)) = (
                Trouble::of(&o.change),
                looks_after(&self.rt.config, &self.store, &o),
            ) else {
                continue;
            };
            if self.is_on_it(&task, &o)? {
                continue;
            }
            self.dealt(&key, true);
            let log = logged(&self.store, &task.id)?;
            if taken_up(&log, trouble, &o) && !failed_again(&log, trouble, &o) {
                continue;
            }
            tracing::info!(
                task = task.id,
                pr = o.item_key,
                kind = o.change.kind,
                "a PR was left in trouble"
            );
            match self.on_trouble(&o).await {
                Err(e) if is_offline(&e.body.message) => self.dealt(&key, false),
                out => out?,
            }
        }
        Ok(())
    }

    /// Those of `found` that stand long enough and were not dealt with here. What is over is
    /// forgotten: it can come again.
    fn left(&self, source_id: &str, found: Vec<Observed>) -> Vec<(String, Observed)> {
        let now = self.rt.clock.now_ms();
        #[allow(clippy::cast_possible_truncation)]
        let wait = (self.rt.config.seconds("CAPTAIN_PR_LEFT_S", LEFT_AFTER_S) * 1000.0) as i64;
        let of = format!("{source_id}|");
        let found: HashMap<String, Observed> = (found.into_iter())
            .map(|o| {
                let key = format!("{of}{}|{}", o.item_key, o.change.observation_key);
                (key, o)
            })
            .collect();
        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
        standing.retain(|k, _| !k.starts_with(&of) || found.contains_key(k));
        let mut left: Vec<(String, Observed)> = (found.into_iter())
            .filter(|(k, _)| {
                let since = standing.entry(k.clone()).or_insert(Some(now));
                since.is_some_and(|s| now - s >= wait)
            })
            .collect();
        left.sort_by(|a, b| a.0.cmp(&b.0));
        left
    }

    fn dealt(&self, key: &str, with: bool) {
        let since = (!with).then(|| self.rt.clock.now_ms());
        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
        standing.insert(key.to_owned(), since);
    }

    /// Somebody is at work on the task or its PR this moment: looked at again at the next poll.
    fn is_on_it(&self, task: &Task, o: &Observed) -> Result<bool, CaptainError> {
        let busy = (self.in_flight.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&task.id);
        let waits = self.conflicts.get(&task.id).is_some() || self.waits.is_waiting(&task.id);
        let news = |e: &serde_json::Value| Observed::of_event(e).map(|n| n.item_key);
        if busy
            || waits
            || (self.news.all().values()).any(|e| news(e).as_ref() == Some(&o.item_key))
        {
            return Ok(true);
        }
        let live = self.store.query(|c| {
            c.run_list(&RunListParams {
                task_id: Some(task.id.clone()),
                live: Some(true),
                ..RunListParams::default()
            })
        })?;
        Ok(live.items.iter().any(|r| r.role != RunRole::Verifier))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trouble_an_agent_or_the_person_has_already_is_not_left() {
        let o = |kind: &str, summary: &str| {
            Observed::of_event(&serde_json::json!({
                "type": "source.observed", "entityId": "s1",
                "payload": { "source": "gh", "itemKey": "a/b#1", "change": {
                    "kind": kind, "observationKey": "k", "summary": summary,
                    "data": { "sha": "0123456789abcdef", "url": "https://github.com/a/b/pull/1" },
                }},
            }))
            .unwrap()
        };
        let ci = o("pr.ci_failed", "PR a/b#1: CI failed on 0123456");
        let conflict = o("pr.conflict", "PR a/b#1: conflicts with its base");
        let sent = |word: &str, from: &str| {
            vec![format!(
                "note: {BACK_NOTE} {word}: x; sent back to its agent{FROM}{from}; its base was at b"
            )]
        };
        let asked = |o: &Observed| {
            vec![format!(
                "note: {NEEDS_YOU}{}.\n{}",
                o.change.summary,
                o.url()
            )]
        };
        assert!(!taken_up(&[], Trouble::Ci, &ci));
        assert!(taken_up(&sent("CI", "0123456789ab"), Trouble::Ci, &ci));
        assert!(!taken_up(&sent("CI", "fedcba987654"), Trouble::Ci, &ci));
        assert!(!taken_up(
            &sent("conflict", "0123456789ab"),
            Trouble::Ci,
            &ci
        ));
        assert!(taken_up(&asked(&ci), Trouble::Ci, &ci));
        let mut back = sent("CI", "0123456789ab");
        assert!(failed_again(&back, Trouble::Ci, &ci));
        assert!(!failed_again(&back, Trouble::Conflict, &conflict));
        back.extend(asked(&ci));
        assert!(!failed_again(&back, Trouble::Ci, &ci), "the person has it");
        assert!(taken_up(&asked(&conflict), Trouble::Conflict, &conflict));
        assert!(!taken_up(&asked(&conflict), Trouble::Ci, &ci));
    }
}

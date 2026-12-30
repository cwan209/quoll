//! The PR a task's own PR stands on. An agent told to split its work into two PRs makes a branch
//! for the lower one and opens it in a way nobody sees, and only the upper one was known to be the
//! task's (Luke, 12/29: two PRs, and the task list showed one).

use std::collections::{BTreeMap, HashSet};

use captain_core::domains::wiki::ArtifactListParams;
use captain_protocol::CaptainError;
use serde_json::Value;

use super::{PrLinks, is_attach_watch, prs_in, task_of_branch};
use crate::domains::git::send_back::logged;
use crate::domains::sources::pr_checks::last_seen;

fn text<'a>(pr: &'a Value, field: &str) -> &'a str {
    pr.get(field).and_then(Value::as_str).unwrap_or_default()
}

fn is_open(pr: &Value) -> bool {
    text(pr, "state") == "OPEN"
}

fn repo(key: &str) -> &str {
    key.rsplit_once('#').map_or(key, |(repo, _)| repo)
}

/// The PR of the same login that `upper` goes into.
fn below<'a>(seen: &'a BTreeMap<String, Value>, upper: &str) -> Option<(&'a String, &'a Value)> {
    let base = text(seen.get(upper).filter(|p| is_open(p))?, "baseRef");
    seen.iter().find(|(key, pr)| {
        !base.is_empty()
            && repo(key) == repo(upper)
            && text(pr, "headRef") == base
            && is_open(pr)
            && !text(pr, "author").is_empty()
            && text(pr, "author") == text(pr, "viewer")
    })
}

/// Whether `said` names the PR, by its address or as `#12`.
fn names(said: &str, key: &str, url: &str) -> bool {
    let number = key.rsplit_once('#').map_or("", |(_, n)| n);
    let short = format!("#{number}");
    let whole = |rest: &str| !rest.starts_with(|c: char| c.is_ascii_digit());
    prs_in(said).iter().any(|(k, _)| k == key)
        || said.contains(url) && !url.is_empty()
        || !number.is_empty() && said.split(&short).skip(1).any(whole)
}

impl PrLinks {
    /// Attaches what stands below the open PRs of tasks, down to the lowest. Only what the task's
    /// own log names: a task can also build on a PR the person made.
    pub fn attach_below(&self) -> Result<(), CaptainError> {
        let (prs, seen) = self.store.query(|c| {
            let mut seen: BTreeMap<String, Value> = BTreeMap::new();
            for source in c.source_list()? {
                let items = c.source_items(&source.id)?;
                seen.extend(items.into_iter().map(|(key, it)| (key, it.snapshot)));
            }
            let prs = c.artifact_list(&ArtifactListParams {
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })?;
            Ok((prs, seen))
        })?;
        let mut open: Vec<(String, String)> = prs
            .iter()
            .flat_map(|a| {
                prs_in(&a.ref_)
                    .into_iter()
                    .map(|(k, _)| (a.task_id.clone(), k))
            })
            .collect();
        let mut known: HashSet<String> = open.iter().map(|(_, key)| key.clone()).collect();
        while let Some((task_id, upper)) = open.pop() {
            let Some((key, pr)) = below(&seen, &upper) else {
                continue;
            };
            let head = text(pr, "headRef");
            if known.contains(key) || self.store.query(|c| task_of_branch(c, head))?.is_some() {
                continue;
            }
            let url = text(pr, "url");
            let said = logged(&self.store, &task_id)?;
            if !said.iter().any(|t| names(t, key, url)) {
                continue;
            }
            if self.attach(&task_id, key, url, &format!("{upper} stands on it"))? {
                known.insert(key.clone());
                open.push((task_id, key.clone()));
            }
        }
        Ok(())
    }

    /// Whether a PR the task is subscribed to is still open, as last seen.
    pub(super) fn has_open_pr(&self, task_id: &str) -> Result<bool, CaptainError> {
        self.store.query(|c| {
            let watches = c.watch_list(Some(task_id))?;
            for a in c.artifact_list(&ArtifactListParams {
                task_id: Some(task_id.to_owned()),
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })? {
                for (key, _) in prs_in(&a.ref_) {
                    let own = |w: &captain_core::Watch| is_attach_watch(w, &key);
                    if watches.iter().any(own)
                        && last_seen(c, &key)?.is_some_and(|s| s.state == "OPEN")
                    {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_named_whole() {
        let url = "https://github.com/acme/app/pull/12";
        for said in [url, "opened #12 and #13", "#12"] {
            assert!(names(said, "acme/app#12", url), "{said}");
        }
        for said in ["#123", "12", "https://github.com/acme/web/pull/12", ""] {
            assert!(!names(said, "acme/app#12", url), "{said}");
        }
    }
}

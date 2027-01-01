//! Two PRs with green checks each can break the default branch together: both declared `const nothing` in
//! one test file, were merged 25 s apart, and nobody knew for 14 minutes that the tests no longer ran (real
//! Claude, 12/29). The second one is tested with the first in it before it is merged, only where both
//! changed the same file. The person's order holds meanwhile.
//!
//! GitHub merges the base into the PR's branch itself: nothing on that branch is rewritten.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use captain_protocol::CaptainError;

use super::Captain;
use super::pr::{Given, PrOrder, Seen, conflict, gh, look};
use super::pr_grew::{Repo, pushed};
use crate::clock::ms_from_iso;
use crate::domains::sources::pace::PrMoved;
use crate::domains::sources::pr_checks::last_seen;
use crate::domains::sources::pr_status::pr_key_of;
use crate::domains::verify::in_flight::InFlightFile;

/// GitHub makes that merge in the background.
const TRIES: u32 = 20;
const PAUSE: Duration = Duration::from_secs(1);
/// Files named to the chat agent.
const SHOWN: usize = 3;

const FOLLOWS: &str = "Their words hold: ask nothing, on no card. Say in one short line that this one follows as soon as it is tested together with what was merged before it. You get a message when its checks have passed: run this again then, with the same --words";

/// The commit of each PR into which the base was merged for this, by address.
#[derive(Debug)]
pub(super) struct Together(InFlightFile<String>);

impl Together {
    pub(super) fn new(home: &Path) -> Self {
        let file = InFlightFile::named(home, "captain-tested-together.json");
        file.load();
        Self(file)
    }

    fn is_in(&self, url: &str, head: &str) -> bool {
        self.0.get(url).is_some_and(|sha| sha == head)
    }

    pub(super) fn over(&self, url: &str) {
        if self.0.get(url).is_some() {
            self.0.forget(url);
        }
    }
}

/// Of `rows` "<sha> <when>", oldest first: whether one came after `since_ms`, and the last one before that.
fn last_known(rows: &str, since_ms: i64) -> (bool, Option<&str>) {
    let mut known = None;
    for row in rows.lines() {
        let Some((sha, at)) = row.split_once(' ') else {
            continue;
        };
        if ms_from_iso(at.trim()).is_some_and(|t| t > since_ms) {
            return (true, known);
        }
        known = Some(sha);
    }
    (false, known)
}

/// The files that this PR changes, and that came into its base after its newest commit was pushed: the
/// checks of a PR run on the two together as they are then.
async fn both_changed(url: &str, seen: &Seen) -> Option<Vec<String>> {
    let base = Repo::of(url).ok()?;
    let (head, into) = (&seen.head_ref_oid, &seen.base_ref_name);
    let what = "[.commits[] | .sha + \" \" + .commit.committer.date] | join(\"\\n\")";
    let rows = (base.ask(&format!("compare/{head}...{into}"), what)).await?;
    if rows.is_empty() {
        return None;
    }
    let at = if let Some(at) = pushed(base.host, seen, head).await {
        at
    } else {
        let date = ".commit.committer.date";
        ms_from_iso(&base.ask(&format!("commits/{head}"), date).await?)?
    };
    let (true, known) = last_known(&rows, at) else {
        return None;
    };
    let names = "[.files[].filename] | join(\"\\n\")";
    let (came, mine) = (
        format!("compare/{}...{into}", known.unwrap_or(head)),
        format!("compare/{into}...{head}"),
    );
    let (came, mine) = tokio::join!(base.ask(&came, names), base.ask(&mine, names));
    let (came, mine) = (came?, mine?);
    let mine: BTreeSet<&str> = mine.lines().collect();
    let both = came.lines().filter(|f| mine.contains(f));
    let both: Vec<String> = both.map(str::to_owned).collect();
    (!both.is_empty()).then_some(both)
}

/// The PR's new commit once GitHub has merged the base into it; None when it does not.
async fn base_merged_in(url: &str, seen: &Seen) -> Option<String> {
    let base = Repo::of(url).ok()?;
    let old = &seen.head_ref_oid;
    let number = url.rsplit('/').next()?;
    let path = format!("repos/{}/pulls/{number}/update-branch", base.repo);
    let only = format!("expected_head_sha={old}");
    let put = ["api", "-X", "PUT", &path, "--hostname", base.host];
    if let Err(e) = gh(&[&put[..], &["-f", &only, "--silent"]].concat()).await {
        tracing::warn!(url, error = %e, "GitHub does not merge the base into the PR");
        return None;
    }
    for _ in 0..TRIES {
        if let Ok(now) = look(url).await
            && now.head_ref_oid != *old
        {
            let parents = "[.commit.committer.date, .parents[].sha] | join(\" \")";
            let of = (base.ask(&format!("commits/{}", now.head_ref_oid), parents)).await?;
            // Else somebody pushed just then.
            return (of.split(' ').nth(1) == Some(old)).then_some(now.head_ref_oid);
        }
        tokio::time::sleep(PAUSE).await;
    }
    None
}

impl Captain {
    /// Has GitHub merge the base into the PR's branch; whether it did.
    pub(super) async fn bring_up_to_date(&self, url: &str, seen: &Seen) -> bool {
        let Some(new) = base_merged_in(url, seen).await else {
            return false;
        };
        if let Some(trees) = self.done_news.worktrees() {
            trees.note_merged_on_github(&seen.head_ref_oid, &new);
        }
        self.together.0.set(url, new);
        true
    }

    /// Refuses the merge of Quoll's own PR while it is not tested together with what was merged before it
    /// and changed the same files. Without checks, or where GitHub does not help, it is merged as ever.
    pub(super) async fn tested_together(
        &self,
        p: &PrOrder,
        given: &Given,
        seen: &Seen,
    ) -> Result<(), CaptainError> {
        let (url, head) = (p.url.as_str(), &seen.head_ref_oid);
        if self.together.is_in(url, head) {
            // Another one may have been merged while its checks ran: that is looked at below.
            self.passed_as_asked(url, seen).map_err(|e| {
                conflict(
                    "not merged yet: its checks together with what was merged before it have not passed"
                        .to_owned(),
                )
                .with_hint(e.body.hint.unwrap_or_else(|| FOLLOWS.to_owned()))
            })?;
        }
        let key = pr_key_of(url).unwrap_or_default();
        let checked = self.store.query(|c| last_seen(c, &key))?;
        if checked.is_none_or(|s| s.checks.is_none()) {
            return Ok(());
        }
        let Some(files) = both_changed(url, seen).await else {
            return Ok(());
        };
        if !self.bring_up_to_date(url, seen).await {
            return Ok(());
        }
        self.merge_green.keep(url, given, &p.words, false);
        self.rt.bus.emit(&PrMoved);
        let mut named = files[..files.len().min(SHOWN)].join(", ");
        if files.len() > SHOWN {
            let _ = write!(named, " and {} more", files.len() - SHOWN);
        }
        Err(conflict(format!(
            "not merged yet: what was merged before it changed {named} too, and the two were never tested together. {} is in this PR now, and its checks run",
            seen.base_ref_name
        ))
        .with_hint(FOLLOWS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_checks_knew_is_no_reason() {
        let rows = "a 2026-12-29T01:00:00Z\nb 2026-12-29T01:10:00Z\nc 2026-12-29T01:20:00Z";
        let at = |t: &str| ms_from_iso(t).unwrap();
        assert_eq!(last_known(rows, at("2026-12-29T00:50:00Z")), (true, None));
        let between = last_known(rows, at("2026-12-29T01:15:00Z"));
        assert_eq!(between, (true, Some("b")));
        assert_eq!(
            last_known(rows, at("2026-12-29T01:20:00Z")),
            (false, Some("c"))
        );
        assert_eq!(last_known("", 0), (false, None));
    }
}

//! An order to merge a PR whose checks have not passed: it is kept until they have (`pr_green.rs`).

use std::time::Duration;

use captain_protocol::CaptainError;

use super::Captain;
use super::pr::{Given, PrOrder, Seen, conflict};
use super::pr_red::ask_first;
use crate::domains::sources::pace::PrMoved;
use crate::domains::sources::pr_checks::last_seen;
use crate::domains::sources::pr_status::pr_key_of;

/// How long to wait for a source's first look at a PR.
const LOOKS: usize = 20;
const BETWEEN: Duration = Duration::from_millis(400);

impl Captain {
    /// Refuses the merge of `p` while its checks run, and keeps it for when they have passed: after a plain
    /// "都合了吧" two PRs were merged 32 and 15 s before their checks were through (real Claude, 12/29). Where they
    /// failed the person has to know it first.
    pub(super) async fn wait_for_checks(
        &self,
        p: &PrOrder,
        given: &Given,
        seen: &Seen,
    ) -> Result<(), CaptainError> {
        let url = p.url.as_str();
        let key = pr_key_of(url).unwrap_or_default();
        // No source had read a PR opened 8 s before the order yet, and it was merged while its checks ran (real
        // Claude, 12/30).
        let checks = match seen.checks() {
            Some(now) => Some(now.to_owned()),
            None => (self.store.query(|c| last_seen(c, &key))?).and_then(|s| s.checks),
        };
        match checks.as_deref() {
            Some("SUCCESS") => return Ok(()),
            // A new commit has none for a few seconds.
            None if !self.merge_green.waits(url) => return Ok(()),
            Some("FAILURE" | "ERROR") => return Err(ask_first(url, seen).await),
            _ => {}
        }
        // A run of the checks that began since the last look went unseen for minutes, and so did its end (real
        // Claude, 12/26).
        if self.merge_green.keep(url, given, &p.words, false) {
            self.rt.bus.emit(&PrMoved);
            self.first_read(url).await?;
        }
        self.passed_as_asked(url, seen)
    }

    /// Waits a little for the first look of a source at the new PR at `url`, which is on its way: only one that
    /// is read brings the news that its checks have passed.
    pub(super) async fn first_read(&self, url: &str) -> Result<(), CaptainError> {
        let key = pr_key_of(url).unwrap_or_default();
        for _ in 0..LOOKS {
            if self.store.query(|c| last_seen(c, &key))?.is_some() {
                break;
            }
            tokio::time::sleep(BETWEEN).await;
        }
        Ok(())
    }

    /// Refuses while the checks of the commit that `seen` has as its newest have not passed.
    pub(super) fn passed_as_asked(&self, url: &str, seen: &Seen) -> Result<(), CaptainError> {
        let key = pr_key_of(url).unwrap_or_default();
        let status = self.store.query(|c| last_seen(c, &key))?;
        let is_read = status.is_some();
        // One seen before the last push says nothing about what would be merged.
        let checks = status
            .filter(|s| s.head_sha == seen.head_ref_oid)
            .and_then(|s| s.checks);
        let what = match checks.as_deref() {
            Some("SUCCESS") => return Ok(()),
            Some("FAILURE" | "ERROR") => "one has failed",
            _ => "they have not yet, as far as Quoll has seen",
        };
        // One that no source reads brings no news.
        let then = if is_read {
            "You get a message as soon as they have: run this again then, with the same --words. Do not ask the person; say in one line that its checks still run and that it is merged by itself once they have passed. Only when they want it merged now, checks or not, run this again with --anyway"
        } else {
            "Run this again when they have. Do not ask the person"
        };
        Err(conflict(format!(
            "Not done: a PR is merged once its checks have passed, and {what}."
        ))
        .with_hint(then.to_owned()))
    }
}

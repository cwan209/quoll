//! A draft that the person ordered to merge. Many repositories run their checks only on PRs that are
//! no draft: each was "skipped", which reads as passed, and Quoll made the PR ready and merged it a
//! second later, with no check ever run on it (exploratory test, 1/1).

use std::time::Duration;

use captain_protocol::CaptainError;

use super::Captain;
use super::pr::{Given, PrOrder, Seen, conflict, gh, look};
use super::pr_github::default_branch;
use super::pr_grew::Repo;
use super::pr_red::ask_first;
use crate::domains::sources::pace::PrMoved;

/// GitHub starts the checks some seconds after the PR is ready.
const LOOKS: usize = 15;
const BETWEEN: Duration = Duration::from_secs(1);

const FOLLOWS: &str = "The person's words hold: no card. Say in one short line that its checks run only now that it is no draft, and that it is merged by itself once they have passed. You get a message then: run this again, with the same --words";

/// Whether more checks may begin once the PR at `url` is no draft.
async fn may_begin(url: &str, seen: &Seen) -> bool {
    if seen.checks().is_some() {
        return seen.has_skipped();
    }
    let Ok(repo) = Repo::of(url) else {
        return false;
    };
    let workflows = repo.ask("actions/workflows", ".total_count").await;
    workflows.is_some_and(|n| n.trim() != "0")
}

impl Captain {
    /// Quoll's own draft at `p` made ready. Refuses the merge when checks begin then, and keeps the
    /// order until they have passed.
    pub(super) async fn out_of_draft(
        &self,
        p: &PrOrder,
        given: &Given,
        seen: Seen,
        own: bool,
    ) -> Result<Seen, CaptainError> {
        let url = p.url.as_str();
        // `merge` says what is wrong with the others.
        if !seen.is_draft || !own || p.anyway || default_branch(url).await? != seen.base_ref_name {
            return Ok(seen);
        }
        let may_begin = may_begin(url, &seen).await;
        gh(&["pr", "ready", url]).await?;
        let mut now = look(url).await?;
        for _ in 0..LOOKS {
            if !may_begin || now.checks() == Some("PENDING") {
                break;
            }
            tokio::time::sleep(BETWEEN).await;
            now = look(url).await?;
        }
        match now.checks() {
            Some("PENDING") => {
                self.merge_green.keep(url, given, &p.words, false);
                self.rt.bus.emit(&PrMoved);
                let why = "not merged yet: this repository checks a PR only once it is no draft. It is none now, and its checks run";
                Err(conflict(why.to_owned()).with_hint(FOLLOWS))
            }
            Some("FAILURE") => Err(ask_first(url, &now).await),
            _ => Ok(now),
        }
    }
}

//! What somebody took out of a stacked PR does not come in with the one above it
//! (`worktrees/cut_below.rs`).

use std::path::Path;

use captain_core::Task;
use captain_protocol::CaptainError;

use super::ShipTrees;
use super::recheck::UNCHECKED;
use super::went_into::WentInto;
use crate::domains::git::worktrees::{Cut, Landed};

/// More of them than that fill the log.
const NAMED: usize = 5;

impl ShipTrees {
    pub(super) async fn cut_below(
        &self,
        repo: &Path,
        upper: &Task,
        went: &WentInto,
    ) -> Result<Option<Cut>, CaptainError> {
        let (Some(below), Some(landed), Some(became)) =
            (went.through.first(), went.heads.first(), &went.became)
        else {
            return Ok(None);
        };
        // The merge is on origin only.
        self.worktrees.fetch_branch(repo, &went.into).await?;
        self.worktrees
            .cut_below(repo, upper, below, (landed, became))
            .await
    }

    pub(super) fn say_cut(
        &self,
        upper: &Task,
        lower: &str,
        gone: &[String],
    ) -> Result<(), CaptainError> {
        if gone.is_empty() {
            return Ok(());
        }
        let mut named: Vec<String> = gone
            .iter()
            .take(NAMED)
            .map(|g| format!("\"{g}\""))
            .collect();
        if gone.len() > NAMED {
            named.push(format!("{} more", gone.len() - NAMED));
        }
        self.note(
            &upper.id,
            format!(
                "Somebody took {} out of the PR of \"{}\" before it was merged, so it is not in this one either. {UNCHECKED}",
                named.join(", "),
                lower
            ),
        )
    }

    pub(super) fn say_all_cut(&self, task: &Task, landed: Vec<Landed>) -> Result<(), CaptainError> {
        for (below, gone) in landed.into_iter().filter_map(|l| l.cut) {
            self.say_cut(task, &below, &gone)?;
        }
        Ok(())
    }
}

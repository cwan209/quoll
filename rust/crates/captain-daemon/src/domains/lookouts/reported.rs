//! What a job outside Quoll hands in, on a clock of its own. Quoll does not start that job and cannot
//! see it, so a report that does not come is told like a page that does not load.

use captain_core::domains::lookouts::{BlindWhy, Lookout, One, ReportParams};
use captain_protocol::{CaptainError, ErrorCode};

use super::looking::Looker;
use super::page::{Page, Unseen};
use super::script;
use crate::clock::ms_from_iso;
use crate::domain::Call;

/// What there is of a job's reports now.
#[derive(Debug)]
pub enum Came {
    /// The last one, when it came, and until when it holds.
    Read(Result<Page, Unseen>, String, i64),
    /// None yet, and it is not late before then.
    NotYet(i64),
    Late,
}

/// A report holds for half as long again as the job takes between two: cron is never exact.
fn holds_until(l: &Lookout, since: &str) -> i64 {
    ms_from_iso(since).unwrap_or_default() + i64::from(l.interval_sec) * 1500
}

/// Whether the job itself said that it could not find out: that is no guess, unlike silence.
pub fn said_so(l: &Lookout, u: &Unseen) -> bool {
    l.reported && u.why == BlindWhy::NotReached && !u.detail.is_empty()
}

impl Looker {
    pub(super) fn take(&self, p: ReportParams, call: &Call) -> Result<One, CaptainError> {
        let id = self.get(&p.id)?.lookout;
        if !id.reported {
            return Err(CaptainError::new(
                ErrorCode::Conflict,
                "it looks by itself and takes no reports",
            )
            .with_hint("add another one with --reported"));
        }
        let said = match (p.text, p.failed) {
            (None, Some(why)) => Err(why),
            (Some(text), None) => Ok(text),
            _ => {
                return Err(CaptainError::new(
                    ErrorCode::Validation,
                    "give either what goes on (--text-file -) or why that is not known (--failed)",
                ));
            }
        };
        let kept = self
            .store
            .command(call, |c, ctx| c.lookout_report(ctx, &id.id, &said))?;
        if !call.opts.dry_run {
            self.soon(&id.id);
        }
        Ok(kept)
    }

    pub(super) fn came(&self, l: &Lookout) -> Result<Came, CaptainError> {
        let now = self.rt.clock.now_ms();
        if let Some(r) = self.store.query(|c| c.lookout_last_report(&l.id))? {
            let until = holds_until(l, &r.at);
            if now < until {
                let read = r.said.map_err(Unseen::not_reached).and_then(script::page);
                return Ok(Came::Read(read, r.at, until));
            }
        }
        // It was just added or turned on: the job has its time.
        let until = holds_until(l, &l.updated_at);
        Ok(if now < until {
            Came::NotYet(until)
        } else {
            Came::Late
        })
    }

    /// The last report, or that none came.
    pub(super) fn handed_in(&self, l: &Lookout) -> Result<Page, Unseen> {
        match self.came(l) {
            Ok(Came::Read(read, ..)) => read,
            Ok(Came::NotYet(_) | Came::Late) => Err(Unseen::not_reached("")),
            Err(e) => Err(Unseen::not_reached(e.body.message)),
        }
    }
}

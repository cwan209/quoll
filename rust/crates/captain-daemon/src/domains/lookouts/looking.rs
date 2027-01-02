//! The looking itself: every few minutes, one lookout at a time, a model only when the page says
//! something new.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use captain_core::domains::lookouts::{
    Blind, BlindWhy, GetParams, Lookout, PageSeen, Sighting, WithSightings,
};
use captain_protocol::{CaptainError, ErrorCode};

use super::files::Files;
use super::judging::{self, Judged};
use super::lines::{News, counters, lines, news};
use super::page::{self, Page, Unseen};
use super::reported::{Came, said_so};
use super::script;
use super::starting::{self, Hit};
use crate::clock::ms_from_iso;
use crate::runtime::Runtime;
use crate::store::Store;

const TICK: Duration = Duration::from_secs(5);
/// The first try after a look that saw nothing.
const RETRY_MS: i64 = 60_000;
/// Counters alone are looked into this often: one of them may mean something after all.
const COUNTERS_MS: i64 = 30 * 60_000;
/// Everything this lookout saw that the daemon goes by.
const ALL: u32 = 500;
const MAX_NOISE: usize = 200;

/// Looks in a row that may fail before the person hears of it. A sign-in does not come back by
/// itself; a page that is down often does.
const fn patience(why: BlindWhy) -> u32 {
    match why {
        BlindWhy::SignIn => 2,
        BlindWhy::NotRead => 3,
        BlindWhy::NotReached => 5,
    }
}

/// How long to wait after the look number `misses` in a row that saw nothing. Each try at a page
/// that no model could read costs a whole answer, so those come further and further apart.
fn pause(why: BlindWhy, misses: u32) -> i64 {
    let minutes = match (why, misses) {
        (_, ..=1) => 1,
        (BlindWhy::NotRead, 2) => 2,
        (BlindWhy::NotRead, 3) => 5,
        (BlindWhy::NotRead, 4) => 15,
        (BlindWhy::NotRead, _) => 30,
        (_, ..=5) => 1,
        _ => 5,
    };
    minutes * RETRY_MS
}

/// This computer has no network at all: that is no news about the page, and the person knows.
fn is_offline(u: &Unseen) -> bool {
    u.detail.contains("ERR_INTERNET_DISCONNECTED")
}

#[derive(Debug)]
pub struct Looker {
    pub(super) rt: Arc<Runtime>,
    pub(super) store: Arc<Store>,
    /// When each is looked at next; absent is now.
    next: Mutex<HashMap<String, i64>>,
    /// One browser at a time, and never two on one profile.
    pub(super) turn: tokio::sync::Mutex<()>,
    /// Those whose sign-in window is open: it holds their profile.
    pub(super) signing_in: Mutex<HashSet<String>>,
    /// What the person is being called for right now.
    pub(super) calling: Mutex<HashSet<String>>,
}

/// What a look found.
enum Found {
    /// By a model that read the page.
    Judged(Vec<Judged>),
    /// By the script or the job itself.
    Listed(Vec<Hit>),
}

/// What was read about the thing with this key: its lines of the list, or else the page.
fn told(found: Option<&Found>, page: &PageSeen, key: &str) -> String {
    match found {
        Some(Found::Listed(hits)) => {
            (hits.iter().find(|h| h.key == key)).map_or_else(String::new, |h| h.text.clone())
        }
        _ => format!("{key}\n\n{}", page.lines.join("\n")),
    }
}

impl Looker {
    pub fn new(rt: &Arc<Runtime>, store: &Arc<Store>) -> Arc<Self> {
        Arc::new(Self {
            rt: Arc::clone(rt),
            store: Arc::clone(store),
            next: Mutex::new(HashMap::new()),
            turn: tokio::sync::Mutex::new(()),
            signing_in: Mutex::new(HashSet::new()),
            calling: Mutex::new(HashSet::new()),
        })
    }

    /// Look at the next tick: it was added, turned on or changed.
    pub fn soon(&self, id: &str) {
        self.next
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
    }

    pub(super) fn is_signing_in(&self, id: &str) -> bool {
        self.signing_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(id)
    }

    /// What goes with a change of its settings.
    pub(super) fn was_set(&self, before: &Lookout, now: &Lookout) -> Result<(), CaptainError> {
        if let (Some(blind), None) = (&before.blind, &now.blind) {
            self.close(blind.ask_id.as_deref(), "turned off or changed")?;
        }
        self.soon(&now.id);
        Ok(())
    }

    pub async fn run(self: Arc<Self>) {
        let mut files = Files::new(&self.rt.config.home);
        loop {
            tokio::select! {
                () = self.rt.shutdown.cancelled() => return,
                () = tokio::time::sleep(TICK) => {}
            }
            files.follow(&self);
            let due = match self.due() {
                Ok(due) => due,
                Err(e) => {
                    tracing::warn!(error = %e, "lookouts");
                    continue;
                }
            };
            for id in due {
                tokio::select! {
                    () = self.rt.shutdown.cancelled() => return,
                    done = self.look(&id) => if let Err(e) = done {
                        tracing::warn!(error = %e, id, "a lookout could not look");
                    },
                }
            }
        }
    }

    fn due(&self) -> Result<Vec<String>, CaptainError> {
        let now = self.rt.clock.now_ms();
        let all = self.store.query(captain_core::Core::lookout_list)?.items;
        let mut out = Vec::new();
        for l in all
            .into_iter()
            .map(|i| i.lookout)
            .filter(|l| l.on && starting::looks(l) && !self.is_signing_in(&l.id))
        {
            let waits =
                || -> Result<bool, CaptainError> {
                    let seen = self.get(&l.id)?.sightings;
                    let misses = self.store.query(|c| c.lookout_page(&l.id))?.misses;
                    // After a look that saw nothing, `next` says when to try again.
                    Ok(misses == 0
                        && l.blind.is_none()
                        && seen.iter().any(|s| judging::is_due(s, now)))
                };
            let next = (self.next.lock())
                .unwrap_or_else(PoisonError::into_inner)
                .get(&l.id)
                .copied();
            if next.is_none_or(|at| at <= now) || waits()? {
                out.push(l.id);
            }
        }
        Ok(out)
    }

    pub(super) fn get(&self, id: &str) -> Result<WithSightings, CaptainError> {
        let p = GetParams {
            id: id.to_owned(),
            limit: Some(ALL),
        };
        self.store.query(|c| c.lookout_get(&p))
    }

    /// Look now. One that is off is left alone.
    pub async fn look(self: &Arc<Self>, id: &str) -> Result<(), CaptainError> {
        let _turn = self.turn.lock().await;
        let WithSightings { lookout, sightings } = match self.get(id) {
            // Removed while it waited for its turn.
            Err(e) if e.code() == ErrorCode::NotFound => return Ok(()),
            got => got?,
        };
        if !lookout.on || !starting::looks(&lookout) || self.is_signing_in(&lookout.id) {
            return Ok(());
        }
        let came = if lookout.reported {
            match self.came(&lookout)? {
                Came::NotYet(until) => {
                    self.rest_until(id, until);
                    return Ok(());
                }
                Came::Late => None,
                Came::Read(_, at, until) => Some((at, until)),
            }
        } else {
            None
        };
        let before = self.store.query(|c| c.lookout_page(id))?;
        let saw = self.saw(&lookout, &sightings, &before).await;
        // Whoever changed or removed it meanwhile wants another look, not this one's answer.
        let same = |now: &Lookout| {
            now.on
                && now.url == lookout.url
                && now.script == lookout.script
                && now.call_when == lookout.call_when
                && now.then == lookout.then
        };
        // Read again: a card or a triage may have come while the model answered.
        let now = match self.get(id) {
            Ok(now) if same(&now.lookout) => now,
            _ => {
                self.soon(id);
                return Ok(());
            }
        };
        let wait = match saw {
            Ok((mut page, found)) => {
                if let Some((at, _)) = &came {
                    page.looked_at = Some(at.clone());
                }
                self.sees_again(&lookout)?;
                if let Some(found) = &found {
                    self.write_down(&now, found, before.judged_at.is_none())?;
                }
                self.keep(id, &page)?;
                let now = self.get(id)?;
                if now.lookout.then.is_some() {
                    let told = |key: &str| told(found.as_ref(), &page, key);
                    self.start_new(&now.lookout, &now.sightings, told).await?;
                } else {
                    self.call(&now.lookout, &now.sightings);
                }
                i64::from(lookout.interval_sec) * 1000
            }
            Err(u) if is_offline(&u) && before.looked_at.is_some() => RETRY_MS,
            Err(unseen) => {
                let pause = match &came {
                    // Nobody knows more before the next report.
                    Some((_, until)) if said_so(&lookout, &unseen) => {
                        until - self.rt.clock.now_ms()
                    }
                    _ => pause(unseen.why, before.misses + 1),
                };
                self.missed(&lookout, before, unseen)?;
                pause
            }
        };
        self.rest_until(id, self.rt.clock.now_ms() + wait);
        if let Some((at, until)) = came {
            let newest = self.store.query(|c| c.lookout_last_report(id))?;
            if newest.is_some_and(|r| r.at != at) {
                // It came during this look.
                self.soon(id);
            } else if wait == i64::from(lookout.interval_sec) * 1000 {
                self.rest_until(id, until);
            }
        }
        Ok(())
    }

    fn rest_until(&self, id: &str, at: i64) {
        self.next
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_owned(), at);
    }

    fn write_down(
        &self,
        now: &WithSightings,
        found: &Found,
        first: bool,
    ) -> Result<(), CaptainError> {
        let all = &now.sightings;
        let seen = match found {
            Found::Judged(judged) => judging::settle(all, judged, first, self.rt.clock.now_ms()),
            Found::Listed(hits) => starting::settle(all, hits, first, &self.rt.clock.now_iso()),
        };
        if seen.is_empty() {
            return Ok(());
        }
        let id = &now.lookout.id;
        let wrote = self
            .store
            .command_as("system", |c, ctx| c.lookout_saw(ctx, id, &seen))?;
        for s in wrote.iter().filter(|s| s.seen.over_at.is_some()) {
            self.close(s.seen.ask_id.as_deref(), "it is over")?;
        }
        Ok(())
    }

    fn keep(&self, id: &str, page: &PageSeen) -> Result<(), CaptainError> {
        self.store
            .command_as("system", |c, ctx| c.lookout_page_put(ctx, id, page))
    }

    /// What there is to read: the person's script says it, or the page does.
    pub(super) async fn source(&self, l: &Lookout) -> Result<Page, Unseen> {
        match &l.script {
            Some(s) => script::run(s, None).await,
            None if l.reported => self.handed_in(l),
            None => page::open(&self.rt, &l.id, &l.url).await,
        }
    }

    /// What the page says now, and what to write down of it.
    async fn saw(
        &self,
        l: &Lookout,
        all: &[Sighting],
        before: &PageSeen,
    ) -> Result<(PageSeen, Option<Found>), Unseen> {
        let page = self.source(l).await?;
        let now = self.rt.clock.now_ms();
        let found = lines(&page.text);
        let mut after = PageSeen {
            looked_at: Some(self.rt.clock.now_iso()),
            misses: 0,
            missing_since: None,
            ..before.clone()
        };
        if starting::lists(l) {
            after.lines = found;
            (after.judged_at).get_or_insert_with(|| self.rt.clock.now_iso());
            return Ok((after, Some(Found::Listed(starting::hits(&page.text)))));
        }
        let long_ago = (before.judged_at.as_deref())
            .and_then(ms_from_iso)
            .is_none_or(|at| now - at >= COUNTERS_MS);
        let ask = match news(&before.lines, &found, &before.noise) {
            News::Nothing => false,
            News::Counters => long_ago,
            News::Changed => true,
        };
        let first = before.judged_at.is_none();
        if !first && !ask && !all.iter().any(|s| judging::is_due(s, now)) {
            // `lines` stays what was last judged, so a counter is still news once it is time.
            return Ok((after, None));
        }
        let judged = judging::ask(&self.rt, l, &page, all)
            .await
            .map_err(|detail| Unseen {
                why: BlindWhy::NotRead,
                detail,
            })?;
        if judged.is_empty() && !first {
            let keys: Vec<&str> = all.iter().map(|s| s.seen.key.as_str()).collect();
            for shape in counters(&before.lines, &found, &keys) {
                if !after.noise.contains(&shape) && after.noise.len() < MAX_NOISE {
                    after.noise.push(shape);
                }
            }
        }
        after.lines = found;
        after.judged_at = Some(self.rt.clock.now_iso());
        Ok((after, Some(Found::Judged(judged))))
    }

    /// One look that saw nothing. The person hears of it once it has lasted, or at once when it has
    /// never seen the page.
    fn missed(&self, l: &Lookout, before: PageSeen, u: Unseen) -> Result<(), CaptainError> {
        tracing::info!(id = l.id, why = ?u.why, detail = u.detail, "a lookout saw nothing");
        let since = (before.missing_since.clone())
            .or_else(|| before.looked_at.clone())
            .unwrap_or_else(|| self.rt.clock.now_iso());
        let misses = before.misses + 1;
        let never = before.looked_at.is_none();
        self.keep(
            &l.id,
            &PageSeen {
                misses,
                missing_since: Some(since.clone()),
                ..before
            },
        )?;
        let known = l.blind.as_ref().is_some_and(|b| b.why == u.why);
        let patience = if said_so(l, &u) { 2 } else { patience(u.why) };
        if known || (misses < patience && !never) {
            return Ok(());
        }
        self.blind(l, since, u)
    }

    fn blind(&self, l: &Lookout, since: String, u: Unseen) -> Result<(), CaptainError> {
        self.sees_again(l)?;
        let ask_id = self.card_blind(l, &u)?;
        let blind = Blind {
            since,
            why: u.why,
            detail: u.detail,
            ask_id: Some(ask_id),
        };
        self.store
            .command_as("system", |c, ctx| c.lookout_blind(ctx, &l.id, Some(&blind)))
            .map(drop)
    }

    fn sees_again(&self, l: &Lookout) -> Result<(), CaptainError> {
        let Some(blind) = &l.blind else {
            return Ok(());
        };
        self.close(blind.ask_id.as_deref(), "it sees the page again")?;
        self.store
            .command_as("system", |c, ctx| c.lookout_blind(ctx, &l.id, None))
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_no_model_can_read_is_tried_less_and_less_often() {
        let minutes = |why, misses| pause(why, misses) / 60_000;
        let read: Vec<_> = (1..7).map(|n| minutes(BlindWhy::NotRead, n)).collect();
        assert_eq!(read, [1, 2, 5, 15, 30, 30]);
        // Looking costs next to nothing, so a page that is down is seen soon after it is back.
        assert_eq!(minutes(BlindWhy::NotReached, 5), 1);
        assert_eq!(minutes(BlindWhy::NotReached, 60), 5);
    }

    #[test]
    fn only_a_computer_without_network_is_offline() {
        let u = |detail: &str| Unseen {
            why: BlindWhy::NotReached,
            detail: detail.into(),
        };
        assert!(is_offline(&u("net::ERR_INTERNET_DISCONNECTED")));
        assert!(!is_offline(&u("net::ERR_NAME_NOT_RESOLVED")));
    }
}

//! Hooks that found the daemon too busy. `capi hook` gives up after a second and leaves the event on
//! disk, where only the next daemon read it: an agent whose turn had begun or ended in that second
//! counted as starting or working for good (exploratory 215, 12/29).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use captain_adapters::RawSignal;

use super::super::spool::{SpoolLine, take_spool};
use super::{Runs, lock};
use crate::clock::ms_from_iso;

/// Before the daemon looks for a lost end of a turn by other ways (`lost_stop.rs`).
const EVERY: Duration = Duration::from_secs(2);

/// By run id.
#[derive(Default)]
pub(super) struct Heard {
    /// When the newest hook that said something ran.
    newest: HashMap<String, i64>,
    /// Read from disk, by event and time: the daemon may still get to the call that was given up.
    from_disk: HashMap<String, HashSet<(String, String)>>,
}

impl Heard {
    pub(super) fn forget(&mut self, run_id: &str) {
        self.newest.remove(run_id);
        self.from_disk.remove(run_id);
    }

    /// Whether a hook that ran after `at` has been heard already.
    pub(super) fn heard_newer(&self, run_id: &str, at: &str) -> bool {
        let newest = self.newest.get(run_id);
        newest.is_some_and(|newest| ms_from_iso(at).is_some_and(|at| at < *newest))
    }

    /// Whether `line` still says how the run is. A `Stop` from before the prompt that is being
    /// worked on would end that turn; the start of a session changes no state.
    fn is_news(&self, line: &SpoolLine) -> bool {
        line.event == "SessionStart"
            || self
                .newest
                .get(&line.run_id)
                .is_none_or(|newest| ms_from_iso(&line.at).is_some_and(|at| at > *newest))
    }
}

impl Runs {
    /// Reads what hooks left on disk, for as long as the daemon runs.
    pub fn watch_spool(&self) {
        let (me, stop) = (self.me.clone(), self.rt.shutdown.clone());
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = stop.cancelled() => return,
                    () = tokio::time::sleep(EVERY) => {}
                }
                let Some(me) = me.upgrade() else { return };
                me.take_late_hooks();
            }
        });
    }

    fn take_late_hooks(&self) {
        for mut line in take_spool(&self.opts.spool_dir) {
            let raw = std::mem::take(&mut line.at);
            line.at = self.rt.clock.as_here(&raw);
            let news = {
                let heard = &mut lock(&self.st).heard;
                let news = heard.is_news(&line);
                if news {
                    let call = (line.event.clone(), raw.clone());
                    let calls = heard.from_disk.entry(line.run_id.clone()).or_default();
                    calls.insert(call);
                }
                news
            };
            tracing::info!(run_id = line.run_id, event = line.event, news, "late hook");
            if news {
                self.ingest_hook(&line.run_id, &line.event, line.payload, Some(raw));
            }
        }
    }

    /// Whether this call of a hook was given up and read from disk since.
    pub fn is_from_disk(&self, run_id: &str, event: &str, at: &str) -> bool {
        lock(&self.st)
            .heard
            .from_disk
            .get_mut(run_id)
            .is_some_and(|calls| calls.remove(&(event.to_owned(), at.to_owned())))
    }

    pub(super) fn heard_hook(&self, run_id: &str, raw: &RawSignal, at: &str) {
        if let (RawSignal::Hook { .. }, Some(at)) = (raw, ms_from_iso(at)) {
            let heard = &mut lock(&self.st).heard;
            let newest = heard.newest.entry(run_id.to_owned()).or_insert(at);
            *newest = at.max(*newest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(event: &str, second: u32) -> SpoolLine {
        SpoolLine {
            run_id: "r".to_owned(),
            event: event.to_owned(),
            payload: serde_json::json!({}),
            at: format!("2026-12-29T10:00:{second:02}.000Z"),
        }
    }

    #[test]
    fn what_ran_before_the_newest_hook_is_old() {
        let mut heard = Heard::default();
        assert!(!heard.heard_newer("r", &line("Stop", 5).at));
        let asks = ms_from_iso(&line("PermissionRequest", 6).at).unwrap();
        heard.newest.insert("r".to_owned(), asks);
        assert!(heard.heard_newer("r", &line("UserPromptSubmit", 5).at));
        assert!(!heard.heard_newer("r", &line("PermissionRequest", 6).at));
        assert!(!heard.heard_newer("r", &line("Stop", 7).at));
        assert!(!heard.heard_newer("other", &line("Stop", 5).at));
    }

    #[test]
    fn an_end_from_before_the_newest_prompt_is_no_news() {
        let mut heard = Heard::default();
        assert!(heard.is_news(&line("Stop", 5)));
        let prompt = ms_from_iso(&line("UserPromptSubmit", 6).at).unwrap();
        heard.newest.insert("r".to_owned(), prompt);
        assert!(!heard.is_news(&line("Stop", 5)));
        // Heard, but too late for the hook to know.
        assert!(!heard.is_news(&line("UserPromptSubmit", 6)));
        assert!(heard.is_news(&line("Stop", 7)));
        assert!(heard.is_news(&line("SessionStart", 5)));
    }
}

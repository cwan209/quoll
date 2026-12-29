//! The person's answer before other news. News that came while Quoll worked on their message was taken in
//! at its next step and seen to first: of six answers that took 46 to 110 s, four had waited for a list
//! of PRs or a merge nobody had asked about just then (real Claude, 12/29). The news that is kept on
//! disk waits for the end of the turn now, and comes as a turn of its own.

use captain_core::RunState;

use super::Captain;

/// A turn can take very long: a task that is done is news all the same.
const AT_MOST_MS: i64 = 120_000;

/// Whether the news waits, and since when it does. `answering`: the person waits for an answer now.
fn waits(since: Option<i64>, answering: bool, now: i64) -> (bool, Option<i64>) {
    if !answering {
        return (false, None);
    }
    let since = since.unwrap_or(now);
    (now - since < AT_MOST_MS, Some(since))
}

impl Captain {
    pub(super) fn news_waits(&self) -> bool {
        let works = self.live().is_some_and(|r| r.state == RunState::Working);
        let now = self.rt.clock.now_ms();
        let mut st = self.lock();
        let (yes, since) = waits(st.news_waits_since, works && st.chat.for_person(), now);
        st.news_waits_since = since;
        yes
    }
}

#[cfg(test)]
mod tests {
    use super::{AT_MOST_MS, waits};

    #[test]
    fn news_waits_for_the_answer_but_not_for_good() {
        assert_eq!(waits(None, false, 5), (false, None));
        assert_eq!(waits(None, true, 5), (true, Some(5)));
        assert_eq!(waits(Some(5), true, 5 + AT_MOST_MS), (false, Some(5)));
        assert_eq!(waits(Some(5), false, 9), (false, None));
    }
}

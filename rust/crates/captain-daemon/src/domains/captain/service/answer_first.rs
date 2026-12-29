//! The person's answer before other news. News that came while Quoll worked on their message was taken in
//! at its next step and seen to first: of six answers that took 46 to 110 s, four had waited for a list
//! of PRs or a merge nobody had asked about just then (real Claude, 12/29). The news that is kept on
//! disk waits for the end of the turn now, and comes as a turn of its own.

use captain_core::{Origin, RunState};
use captain_protocol::{CaptainError, ErrorCode};

use super::Captain;

/// A turn can take very long: a task that is done is news all the same.
const AT_MOST_MS: i64 = 120_000;

const KEPT: &str = "Kept, not shown yet: the person waits for your answer. This list follows by itself right after it. Write the answer now, and do not send the list again.";
const DROPPED: &str = "Your last list of PRs was not shown: the person wrote again before it could follow. Send it anew only if it still tells them something.";

/// A list of PRs that follows the answer: three of three stood before it (real Claude, 12/29).
#[derive(Debug, Clone)]
pub(super) struct ListLater {
    run: String,
    text: String,
    /// The newest words of the person when it was written.
    heard: Option<String>,
}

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

    /// An error that says so when the list waits for the answer to the person.
    pub(super) fn list_waits(&self, run: &str, text: &str) -> Result<(), CaptainError> {
        if !self.news_waits() {
            return Ok(());
        }
        let list = ListLater {
            run: run.to_owned(),
            text: text.to_owned(),
            heard: self.newest_said()?,
        };
        self.lock().list_later = Some(list);
        Err(CaptainError::new(ErrorCode::Conflict, KEPT))
    }

    /// Shows the list that waited, once the person has their answer.
    pub(super) fn say_list_later(&self) {
        if self.lock().list_later.is_none() || self.news_waits() {
            return;
        }
        let list = self.lock().list_later.take();
        let Some(list) = list else {
            return;
        };
        match self.newest_said() {
            Ok(heard) if heard == list.heard => {}
            Ok(_) => return self.mention(Origin::System, DROPPED),
            Err(e) => tracing::warn!(error = %e, "a list of PRs waited, and may be old"),
        }
        // What moved since it was written comes as news of the list, like after any other.
        if let Err(e) = self.show_pr_list(&list.run, &list.text) {
            tracing::warn!(error = %e, "a list of PRs that waited could not be shown");
        }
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

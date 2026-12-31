//! What an agent writes on GitHub stands there under the person's own name. Whether it was asked to is
//! told in its brief and judged by Claude's auto mode: a card for each comment, and its words compared
//! with the person's, cost more than they saved (Luke, 12/31). Two things stay: a check writes
//! nothing there, and nobody approves or refuses a PR for the person.

use captain_adapters::Posting;
use captain_core::RunRole;
use serde_json::Value;

use super::Runs;
use crate::domains::subscriptions::own_words::remember;

const A_VERDICT: &str = "Refused: approving a PR or asking for changes on it is the person's own word, so no agent does it for them. A comment is fine if the person asked for one: `gh pr comment <the PR's full URL> --body '<text>'`. Otherwise put it in your evidence.";
const A_CHECK: &str =
    "Refused: a check writes nothing on GitHub. What you found goes in your verdict.";

impl Runs {
    /// The hook's reply that keeps an agent's words off GitHub; `None` lets the command go on.
    pub fn hold_post(&self, run_id: &str, event: &str, payload: &Value) -> Option<String> {
        let run = self.get(run_id).ok()?;
        let adapter = self.adapter(&run.adapter).ok()?;
        let why = match adapter.posting(event, payload)? {
            _ if run.role == RunRole::Verifier => A_CHECK,
            Posting::Verdict => A_VERDICT,
            // Else it comes back as news of the person's.
            Posting::One(post) => {
                remember(&self.rt.config.home, &post.text, self.rt.clock.now_ms());
                return None;
            }
            Posting::Unclear => return None,
        };
        tracing::info!(run_id, why, "an agent's words did not go to GitHub");
        adapter.refusal_reply(why)
    }
}

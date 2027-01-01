//! A merge that GitHub refuses by a rule of the repository, as most companies have one: a colleague
//! approves first, or the branch has the newest main. `gh` calls both "not mergeable", as it does a
//! conflict, so Quoll made a task to solve one that was not there (exploratory test, 1/1).

use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;

use super::Captain;
use super::pr::{Given, PrOrder, Seen, conflict, gh};
use super::pr_solved::is_theirs;
use crate::domains::sources::pace::PrMoved;

/// `gh` itself proposes this.
const NOT_AROUND: &str = "Do not go round the rule with `--admin`: that is the person's to decide";
const APPROVED_FIRST: &str = "The person's words hold: no card. Say in one short line that a colleague has to approve it first and that it is merged by itself then. You get a message when they have: run this again then, with the same --words. Do not go round the rule with `--admin`";
const NEWEST: &str = "The person's words hold: no card. Say in one short line that it follows once its checks have passed with the newest changes in it. You get a message then: run this again, with the same --words";

/// What of the repository's rules is in the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rule {
    /// The branch must have all of its base.
    Behind,
    /// An approval, a check that has to pass, a comment that is not resolved.
    Blocked,
}

impl Rule {
    /// In `gh`'s own words (`blockedReason` in its `pr merge`).
    pub(super) fn of(e: &CaptainError) -> Option<Self> {
        let why = &e.body.message;
        if e.body.code != ErrorCode::Conflict {
            None
        } else if why.contains("not up to date with the base branch") {
            Some(Self::Behind)
        } else if why.contains("base branch policy prohibits the merge") {
            Some(Self::Blocked)
        } else {
            None
        }
    }
}

/// Whether the PR at `url` waits for somebody's approval.
async fn needs_approval(url: &str) -> bool {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Now {
        review_decision: Option<String>,
    }
    let Ok(out) = gh(&["pr", "view", url, "--json", "reviewDecision"]).await else {
        return false;
    };
    serde_json::from_str::<Now>(&out.stdout)
        .is_ok_and(|now| now.review_decision.as_deref() == Some("REVIEW_REQUIRED"))
}

impl Captain {
    /// What the chat agent reads when GitHub refused the merge of `p` with `e`. The order for a PR that
    /// Quoll or the person opened is kept until the rule is met, where that comes by itself.
    pub(super) async fn by_the_rules(
        &self,
        p: &PrOrder,
        given: &Given,
        seen: &Seen,
        own: bool,
        e: CaptainError,
    ) -> CaptainError {
        let Some(rule) = Rule::of(&e) else {
            return e;
        };
        let url = p.url.as_str();
        if !own && !is_theirs(url).await {
            return e.with_hint(NOT_AROUND);
        }
        let (why, then) = match rule {
            Rule::Behind => {
                if !self.bring_up_to_date(url, seen).await {
                    return e.with_hint(NOT_AROUND);
                }
                let why = format!(
                    "not merged yet: this repository takes a PR only with the newest {} in it. That is in this PR now, and its checks run",
                    seen.base_ref_name
                );
                (why, NEWEST)
            }
            Rule::Blocked if needs_approval(url).await => (
                "not merged yet: this repository wants a colleague's approval first".to_owned(),
                APPROVED_FIRST,
            ),
            Rule::Blocked => return e.with_hint(NOT_AROUND),
        };
        self.merge_green.keep(url, given, &p.words, false);
        if rule == Rule::Blocked {
            self.merge_green.wait_for_approval(url);
        }
        self.rt.bus.emit(&PrMoved);
        conflict(why).with_hint(then)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reason_of_gh_is_told_apart() {
        let of = |why: &str| {
            let said =
                format!("GitHub refused: X Pull request acme/app#14 is not mergeable: {why}.");
            Rule::of(&conflict(said))
        };
        let policy = "the base branch policy prohibits the merge";
        assert_eq!(of(policy), Some(Rule::Blocked));
        let behind = "the head branch is not up to date with the base branch";
        assert_eq!(of(behind), Some(Rule::Behind));
        assert_eq!(of("the merge commit cannot be cleanly created"), None);
    }
}

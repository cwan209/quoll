//! Comments that programs leave on a PR: code owners, coverage, quality gates. Each was a card that
//! asked the person to read it, three for one PR (Luke, 12/30). What only informs needs nobody, and
//! a check that failed is work for the task's agent, as failed CI is.
//!
//! GitHub says which authors are apps. A program that writes under an ordinary account counts as a
//! person: a card too many is better than somebody's words that nobody saw.

use std::sync::LazyLock;

use captain_core::Ask;
use captain_protocol::pr_card::comments;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::github_pr::{PrComment, PrItem};
use crate::domains::subscriptions::service::ChangeView;

/// The field of a change's data that holds a [`Report`].
pub const REPORT: &str = "report";

/// What an app's comment asks of anyone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Report {
    /// Something failed, or it has remarks on the code.
    Trouble,
    /// It only informs.
    Nothing,
}

/// "0 failed", "no new errors", "errors: 0", and addresses, whose words say nothing.
static NO_FAILURE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?ix) https?://\S+ | <!--(?s:.*?)-->
        | \b(?:0|no|zero|without(?:\s+any)?)\s+(?:\w+\s+)?(?:fail\w*|errors?|vulnerabilit\w+)\b
        | \b(?:failed|failures?|errors?|vulnerabilities)\b[\s:|*]*\b0\b(?:[^.%\d]|$)",
    )
    .ok()
});
static FAILURE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:fail(?:ed|s|ing|ures?)?|errors?|(?:not|n't)\s+pass(?:ed)?|vulnerabilit(?:y|ies))\b",
    )
    .ok()
});

/// `None` for a person's comment.
#[must_use]
pub fn report_of(c: &PrComment, pr: &PrItem) -> Option<Report> {
    if !c.bot || c.author == pr.viewer {
        return None;
    }
    let remarks = |i: &super::github_pr::InlineComment| !i.reply && !i.body.trim().is_empty();
    let trouble = c.inline.iter().any(remarks) || says_failure(&c.body, &pr.title);
    Some(if trouble {
        Report::Trouble
    } else {
        Report::Nothing
    })
}

/// `title`: often repeated in such a comment, and "Fix login error" is no failure.
fn says_failure(body: &str, title: &str) -> bool {
    let (Some(no), Some(yes)) = (&*NO_FAILURE, &*FAILURE) else {
        return true;
    };
    let body = if title.trim().is_empty() {
        body.to_owned()
    } else {
        body.replace(title, " ")
    };
    yes.is_match(&no.replace_all(&body, " "))
}

/// What the source said of the app's comment that `change` is about. `None` for anything else, and
/// for an app the person trusts by name (`trustedLogins`): its comments reach agents like theirs.
#[must_use]
pub fn report_in(change: &ChangeView) -> Option<Report> {
    if change.kind != "pr.commented" || change.data.get("trusted") == Some(&Value::Bool(true)) {
        return None;
    }
    Report::deserialize(change.data.get(REPORT)?).ok()
}

/// Whether the card `a` is about a comment that only informs, by the PR as last polled.
#[must_use]
pub fn only_informs(a: &Ask, snapshot: &Value) -> bool {
    let Ok(pr) = PrItem::deserialize(snapshot) else {
        return false;
    };
    let informs = |part: &&str| {
        let url = part.lines().nth(1).unwrap_or_default();
        let mut said = pr.comments.iter().filter(|c| c.url == url);
        said.next()
            .is_some_and(|c| !c.trusted && report_of(c, &pr) == Some(Report::Nothing))
    };
    let parts = comments(&a.body);
    !parts.is_empty() && parts.iter().all(informs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_told_from_a_report_that_all_is_well() {
        for failed in [
            "## Quality Gate Result\n- **Result**: :exclamation: Error\n- **Pull Request**: #12",
            "❌ Deploy preview failed. https://ci.test/1",
            "2 failed, 10 passed",
            "Quality gate did not pass",
            "Found 1 high vulnerability",
            "| Errors | 3 |",
            "0 errors, 2 failures",
        ] {
            assert!(says_failure(failed, "Add login"), "{failed}");
        }
        for fine in [
            "",
            "Code owners whose approval is needed:\n- @acme/web",
            "Quality Gate passed\n0 failed, 12 passed, no new errors",
            "| Failed | 0 |\n| Passed | 12 |",
            "**Errors:** 0",
            "Coverage 81% (+0.2%) https://ci.test/errors/failed",
            "Preview of \"Fix login error\" is ready",
            "<!-- failed: marker -->All good",
        ] {
            assert!(!says_failure(fine, "Fix login error"), "{fine}");
        }
    }
}

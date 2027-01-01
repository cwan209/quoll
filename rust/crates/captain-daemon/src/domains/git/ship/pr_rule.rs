//! A rule of the repository that holds back a merge, and what the person's button does then
//! (`pr_buttons.rs`). Without it they read `gh`'s advice to use `--auto` or `--admin`, went to GitHub
//! to press "Update branch", and came back to press merge once more (exploratory test, 1/1).

use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;
use serde_json::json;

use super::ShipTrees;
use super::pr_buttons::{How, Merge, repo_of};
use crate::domains::sources::pace::PrMoved;
use crate::domains::sources::pr_checks::last_seen;
use crate::domains::sources::pr_status::pr_key_of;

/// What of the repository's rules is in the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::domains) enum Rule {
    /// The branch must have all of its base.
    Behind,
    /// An approval, a check that has to pass, a comment that is not resolved.
    Blocked,
}

impl Rule {
    /// In `gh`'s own words (`blockedReason` in its `pr merge`).
    pub(in crate::domains) fn of(e: &CaptainError) -> Option<Self> {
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

/// Whether a check still runs, in `gh`'s `statusCheckRollup`.
fn runs(answer: &str) -> bool {
    #[derive(Deserialize)]
    struct Check {
        conclusion: Option<String>,
        state: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Now {
        status_check_rollup: Option<Vec<Check>>,
    }
    let now: Option<Now> = serde_json::from_str(answer).ok();
    let checks = now.and_then(|n| n.status_check_rollup).unwrap_or_default();
    checks.iter().any(|c| {
        let said = c.conclusion.as_deref().filter(|w| !w.is_empty());
        let said = said.or(c.state.as_deref()).unwrap_or_default();
        ["", "PENDING", "EXPECTED"].contains(&said)
    })
}

impl ShipTrees {
    /// Refuses the merge of a PR that the person saw without checks to wait for, when they have begun
    /// since: many repositories start them once a PR is no draft, and the app reads that up to a minute later.
    pub(super) async fn not_checked_yet(&self, task: &str, url: &str) -> Result<(), CaptainError> {
        let key = pr_key_of(url).unwrap_or_default();
        let seen = self.store.query(|c| last_seen(c, &key))?;
        if seen.is_none_or(|s| matches!(s.checks.as_deref(), Some("PENDING" | "EXPECTED"))) {
            return Ok(());
        }
        let now = ["pr", "view", url, "--json", "statusCheckRollup"];
        if !runs(&self.gh_on(task, &now).await?.stdout) {
            return Ok(());
        }
        self.rt.bus.emit(&PrMoved);
        Err(CaptainError::new(
            ErrorCode::Conflict,
            "its checks have just begun: merge it once they have passed",
        )
        .with_data(json!({ "rule": "running" })))
    }

    /// After GitHub refused the merge of `p` with `e`: a branch that is behind gets the
    /// newest of its base, and GitHub merges it once the checks have passed, where the repository lets it.
    pub(super) async fn past_the_rule(
        &self,
        task: &str,
        p: &Merge,
        how: How,
        e: CaptainError,
    ) -> Result<(), CaptainError> {
        let url = p.url.as_str();
        let refused = |why: &str, rule: &str| {
            Err(CaptainError::new(ErrorCode::Conflict, why).with_data(json!({ "rule": rule })))
        };
        match Rule::of(&e) {
            None => return Err(e),
            Some(Rule::Blocked) => {
                return refused(
                    "a rule of this repository does not let it in yet: an approval, a check that has to pass or a comment that is not resolved",
                    "blocked",
                );
            }
            Some(Rule::Behind) => {}
        }
        let (Some(repo), Some((_, number))) = (repo_of(url), url.rsplit_once('/')) else {
            return Err(e);
        };
        let (host, repo) = match repo.split('/').collect::<Vec<_>>()[..] {
            [host, owner, name] => (host, format!("{owner}/{name}")),
            _ => ("github.com", repo.to_owned()),
        };
        let path = format!("repos/{repo}/pulls/{number}/update-branch");
        let mut put = vec!["api", "-X", "PUT", &path, "--hostname", host, "--silent"];
        let only = p.head_sha.as_ref();
        let only = only.map(|sha| format!("expected_head_sha={sha}"));
        put.extend(only.iter().flat_map(|only| ["-f", only]));
        if self.gh_on(task, &put).await?.code != 0 {
            return refused(
                "its branch does not have the newest changes of the branch it goes into, and GitHub could not put them in",
                "behind",
            );
        }
        let later = ["pr", "merge", url, how.flag(), "--auto"];
        if self.gh_on(task, &later).await?.code != 0 {
            return refused(
                "its branch did not have the newest changes of the branch it goes into. They are in now: merge it once its checks have passed",
                "updated",
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_without_a_result_still_runs() {
        let of = |rollup: &str| runs(&format!(r#"{{"statusCheckRollup":{rollup}}}"#));
        assert!(of(
            r#"[{"conclusion":"SUCCESS"},{"conclusion":"","status":"QUEUED"}]"#
        ));
        assert!(of(r#"[{"state":"PENDING"}]"#));
        assert!(!of(r#"[{"conclusion":"SKIPPED"},{"state":"SUCCESS"}]"#));
        assert!(!of("[]") && !of("null") && !runs("gh: not found"));
    }

    #[test]
    fn each_reason_of_gh_is_told_apart() {
        let of = |why: &str| {
            let said =
                format!("GitHub refused: X Pull request acme/app#14 is not mergeable: {why}.");
            Rule::of(&CaptainError::new(ErrorCode::Conflict, said))
        };
        let policy = "the base branch policy prohibits the merge";
        assert_eq!(of(policy), Some(Rule::Blocked));
        let behind = "the head branch is not up to date with the base branch";
        assert_eq!(of(behind), Some(Rule::Behind));
        assert_eq!(of("the merge commit cannot be cleanly created"), None);
    }
}

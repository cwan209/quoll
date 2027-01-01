//! A rule of the repository that holds back a merge, and what the person's button does then
//! (`pr_buttons.rs`). Without it they read `gh`'s advice to use `--auto` or `--admin`, went to GitHub
//! to press "Update branch", and came back to press merge once more (exploratory test, 1/1).

use captain_protocol::{CaptainError, ErrorCode};
use serde_json::json;

use super::ShipTrees;
use super::pr_buttons::{How, Merge, repo_of};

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

impl ShipTrees {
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

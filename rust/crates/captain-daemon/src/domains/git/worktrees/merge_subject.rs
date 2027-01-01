//! How Quoll names its merges: in git's own words. `Merge quoll/x`, as it was until 12/31, is no
//! merge to commitlint, so in a repository that checks its commits every pull request made of
//! subtasks was red for a commit that no agent wrote. Branches still have merges of that name.

/// Of the branch `branch` here.
#[must_use]
pub fn merge_of(branch: &str) -> String {
    format!("Merge branch '{branch}'")
}

/// Of `branch` as it is on `remote`.
#[must_use]
pub fn merge_of_remote(remote: &str, branch: &str) -> String {
    format!("Merge remote-tracking branch '{remote}/{branch}'")
}

/// The branch of a merge that Quoll made. What git writes for a merge of an agent names the branch
/// it goes into too.
#[must_use]
pub fn merged_branch(subject: &str) -> Option<&str> {
    let what = subject.trim_end().strip_prefix("Merge ")?;
    let quoted = what.strip_prefix("branch '");
    let of = match quoted {
        Some(rest) => rest.strip_suffix('\'')?,
        None => what,
    };
    // A branch has no space in its name.
    (!of.is_empty() && !of.contains(' ')).then_some(of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quolls_own_merges_are_told_from_those_of_others() {
        assert_eq!(merged_branch(&merge_of("quoll/a-1")), Some("quoll/a-1"));
        assert_eq!(merged_branch("Merge quoll/a-1"), Some("quoll/a-1"), "older");
        assert_eq!(merged_branch("Merge captain/t_1\n"), Some("captain/t_1"));
        for other in [
            "Merge branch 'quoll/a-1' into quoll/b-2",
            "Merge branch 'quoll/a-1' of github.com:acme/app",
            "Merge pull request #1 from acme/a",
            "Merge remote-tracking branch 'origin/quoll/a-1'",
            "Merge branch 'quoll/a-1': in place of its earlier commits",
            "Merge ",
            "feat: a",
        ] {
            assert_eq!(merged_branch(other), None, "{other}");
        }
    }
}

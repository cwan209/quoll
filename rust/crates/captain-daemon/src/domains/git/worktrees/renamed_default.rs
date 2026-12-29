//! The default branch renamed on the host while this repository still knows it as `main`: `git fetch`
//! of it failed as if offline, so every task started from the old code for good, and its PR was
//! refused ("Base ref must be a branch"; exploratory test, 12/29).

use std::path::Path;

use super::Worktrees;
use crate::domains::git::cmd::{GitOptions, git};

/// What git says when origin answered that it has no such branch.
pub(super) const NO_SUCH_REF: &str = "couldn't find remote ref";

/// The default branch in the answer to `git ls-remote --symref <remote> HEAD <old>`, unless `old`
/// (a full ref) is there too: then it was not renamed, and which of the two is meant is not ours
/// to say.
fn renamed_to<'a>(answer: &'a str, old: &str) -> Option<&'a str> {
    let mut lines = answer.lines().filter_map(|l| l.split_once('\t'));
    if lines.clone().any(|(_, name)| name == old) {
        return None;
    }
    lines.find_map(|(what, name)| {
        let to = what.strip_prefix("ref: refs/heads/")?;
        (name == "HEAD").then_some(to)
    })
}

impl Worktrees {
    /// Whether origin has another default branch in place of `name`. If so it is this repository's
    /// from now on, as after `git remote set-head origin -a`.
    pub async fn default_renamed(&self, repo: &Path, name: &str) -> bool {
        let opts = GitOptions {
            network: true,
            ..self.git_options(repo)
        };
        let remote = self.remote_name(repo).await;
        let old = format!("refs/heads/{name}");
        let ask = ["ls-remote", "--symref", &remote, "HEAD", &old];
        let answer = Box::pin(git(repo, &ask, &opts)).await;
        let Some(to) = renamed_to(&answer.stdout, &old).filter(|_| answer.code == 0) else {
            return false;
        };
        let theirs = self.remote_ref(repo, to).await;
        let spec = format!("+refs/heads/{to}:{theirs}");
        if self.fetch(repo, &spec, None).await.code != 0 {
            return false;
        }
        let head = self.remote_ref(repo, "HEAD").await;
        let set = self.raw(repo, &["symbolic-ref", &head, &theirs]).await;
        tracing::info!(repo = %repo.display(), from = name, to, "the default branch was renamed on origin");
        set.code == 0
    }
}

#[cfg(test)]
mod tests {
    use super::renamed_to;

    #[test]
    fn a_default_branch_is_renamed_only_when_the_old_one_is_gone() {
        let new = "ref: refs/heads/trunk\tHEAD\n1a2b\tHEAD\n";
        assert_eq!(renamed_to(new, "refs/heads/main"), Some("trunk"));
        let both = format!("{new}1a2b\trefs/heads/main\n");
        assert_eq!(renamed_to(&both, "refs/heads/main"), None);
        assert_eq!(renamed_to("", "refs/heads/main"), None);
        assert_eq!(renamed_to("1a2b\tHEAD\n", "refs/heads/main"), None);
    }
}

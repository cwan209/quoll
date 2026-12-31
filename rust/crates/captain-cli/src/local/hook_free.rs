//! `capi hook PreToolUse --plain-bash --free`: Quoll's chat agent runs commands on the person's
//! computer itself (Luke 12/29: "Captain应该能做一些不需要创建task的小事"). Claude's auto mode judges each
//! one. Pushes, branches and pull requests are for the repository's own rules to limit (Luke 12/31:
//! "guardrail靠repo本身来specify"). Refused here is a merge, which goes through `capi`, and `rm` of what
//! nothing makes again.

use super::hook_bash::{NO_WAIT, REFUSED, substitutes};
use super::hook_shell::{Call, calls, program};

const MERGES: &str = "Refused: a merge goes through `capi captain pr merge <PR url> --words '<their words>'`, \
which waits for its checks and tells them. Do not try it another way.";

/// "Throw away my changes" removed a new file for good, twice out of two (real Claude, 12/30).
const TRASH: &str = "Refused: `rm` cannot be undone. Move it to the Trash instead: \
`mv <path> ~/.Trash/<name>-<time>` on a Mac, `gio trash <path>` on Linux, and say that it is there. \
What a build makes again (`node_modules`, `target`, `dist`…) and files under /tmp may be removed.";

/// Folders a build or an install fills again.
const MADE_AGAIN: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    "coverage",
];

const IDENTITY: &str = "Refused: you speak to Quoll as yourself. Leave its CAPTAIN_* variables and \
its key file alone.";

/// Why the chat agent may not run `command`, or `None` to leave it to auto mode.
pub(super) fn refusal(command: &str) -> Option<&'static str> {
    if command.contains("CAPTAIN_") || command.contains("user.key") {
        return Some(IDENTITY);
    }
    let calls = calls(command);
    let capi = |c: &Call| {
        let first = c.words.first().map(String::as_str);
        !c.inside && matches!(first, Some("capi" | "quoll"))
    };
    // The text of a brief is where a stray backtick ran a command (#752).
    if calls.iter().any(capi) && substitutes(command) {
        return Some(REFUSED);
    }
    calls.iter().find_map(|c| judge(&c.words))
}

fn judge(words: &[String]) -> Option<&'static str> {
    let plain: Vec<&str> = words.iter().map(String::as_str).collect();
    match plain.as_slice() {
        ["sudo", ..] => {
            let behind = words.iter().skip(1).skip_while(|w| w.starts_with('-'));
            judge(&program(&behind.cloned().collect::<Vec<_>>()))
        }
        ["capi" | "quoll", "wait", ..] => Some(NO_WAIT),
        ["rm", args @ ..] => (!only_made_again(args)).then_some(TRASH),
        ["gh", args @ ..] => gh_merges(args).then_some(MERGES),
        _ => None,
    }
}

fn only_made_again(args: &[&str]) -> bool {
    let mut paths = args.iter().filter(|w| !w.starts_with('-')).peekable();
    paths.peek().is_some()
        && paths.all(|p| {
            let p = p.trim_end_matches('/');
            let temporary = ["/tmp/", "/private/tmp/", "$TMPDIR/"]
                .iter()
                .any(|t| p.starts_with(t));
            !p.contains("..")
                && (temporary
                    || p.rsplit('/')
                        .next()
                        .is_some_and(|n| MADE_AGAIN.contains(&n)))
        })
}

/// `gh pr merge`, and the same through `gh api`.
fn gh_merges(args: &[&str]) -> bool {
    match args {
        // `gh pr -R o/r merge 5`.
        ["pr", rest @ ..] => {
            let mut words = rest
                .iter()
                .filter(|w| !w.starts_with('-') && !w.contains('/'));
            words.next() == Some(&"merge")
        }
        ["api", rest @ ..] => (rest.iter()).any(|w| {
            let path = w.split('?').next().unwrap_or_default();
            path.contains("/pulls/") && path.ends_with("/merge")
                || [
                    "mergePullRequest",
                    "enablePullRequestAutoMerge",
                    "enqueuePullRequest",
                ]
                .iter()
                .any(|m| w.contains(m))
        }),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_person_wants_done_on_their_computer_runs() {
        for cmd in [
            // The command of 12/29, word for word but for the names.
            "cd /Users/l/repos/app && git fetch origin feat/ABC-1-log && git worktree add /Users/l/repos/app-12 FETCH_HEAD && open -a GoLand /Users/l/repos/app-12",
            "git -C /r fetch origin",
            "git pull --ff-only",
            "git switch main",
            "git checkout -b try",
            "rm -rf ./node_modules /tmp/x/a.log",
            "bash -c 'make test && git status'",
            "timeout 60 git fetch origin",
            "git worktree remove /r/app-12",
            "git stash list",
            "git -C /r/app-12 reset --soft 613bce2a",
            "git commit -am 'fix a typo'",
            "git merge main",
            "gh run rerun 12",
            "git log --grep 'reset the push'",
            "df -h && du -sh ~/Downloads",
            "for d in *; do ls $d; done",
            "echo \"$(date)\"",
            "gh pr view 12 --json title",
            "t=$(gh pr view 12 --json title) && echo \"$t\"",
            "git commit -m 'before; git push'",
            "cat > /tmp/notes.md <<'EOF'\ngit push\nrm a\nEOF",
            "git checkout -t origin/dev",
            "git checkout -bfix main",
            "git switch -cfix",
            "git branch -uorigin/fix",
            "git clean -nd",
            "id=$(capi task list --json | jq -r '.items[0].id')",
            "gh api repos/a/b/pulls/1",
            "lsof -i :3000 | head",
            "capi task list --json | jq '.items'",
        ] {
            assert_eq!(refusal(cmd), None, "{cmd}");
        }
    }

    /// Luke 12/31: "全部放开". The repository says what may be pushed, and auto mode judges the rest.
    #[test]
    fn pushes_branches_and_pull_requests_run() {
        for cmd in [
            "git push",
            "git push origin main",
            "git -C /r push origin 1a2b3c:refs/heads/quoll/x",
            "git push --force-with-lease",
            "gh pr create --fill",
            "gh pr edit 12 --title 'Fix login' --add-reviewer rosa",
            "gh pr comment 12 --body 'merge it when green'",
            "gh pr ready 12",
            "gh api repos/a/b/issues -f title=x",
            "gh api graphql -f query='{viewer{login}}'",
            "git reset --hard",
            "git checkout -- src/a.rs",
            "git stash",
            "git clean -fd",
            "git branch -D dev",
            "git merge main && git push",
        ] {
            assert_eq!(refusal(cmd), None, "{cmd}");
        }
    }

    #[test]
    fn a_merge_goes_through_capi() {
        for cmd in [
            "gh pr merge 12",
            "gh pr -R a/b merge 12 --squash",
            "bash -c 'gh pr merge 1'",
            "GH_TOKEN=\"$(gh auth token)\" gh pr merge 1",
            "gh api -X PUT repos/a/b/pulls/1/merge",
            "gh api graphql -f query='mutation{mergePullRequest(input:{})}'",
        ] {
            assert_eq!(refusal(cmd), Some(MERGES), "{cmd}");
        }
    }

    #[test]
    fn files_go_to_the_trash() {
        for cmd in [
            "rm ideas.txt",
            "rm -rf src",
            "cd /r && rm -f a b",
            "rm -rf target/../src",
            "\\rm a",
            "ls | xargs -I {} rm {}",
        ] {
            assert_eq!(refusal(cmd), Some(TRASH), "{cmd}");
        }
        assert_eq!(refusal("mv ideas.txt ~/.Trash/ideas.txt-1207"), None);
    }

    #[test]
    fn it_stays_itself_and_never_waits() {
        assert_eq!(
            refusal("env -u CAPTAIN_RUN_ID capi plan approve t"),
            Some(IDENTITY)
        );
        assert_eq!(refusal("cat ~/.captain/user.key"), Some(IDENTITY));
        assert_eq!(refusal("ls; capi wait --any t_1:done"), Some(NO_WAIT));
        assert_eq!(
            refusal("capi task new x --acceptance \"run `make`\""),
            Some(REFUSED)
        );
    }
}

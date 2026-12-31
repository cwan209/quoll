//! `capi hook PreToolUse --plain-bash --free`: Quoll's chat agent runs commands on the person's
//! computer itself (Luke 12/29: "Captain应该能做一些不需要创建task的小事"). Claude's auto mode judges each
//! one. Refused here is only what a model's judgement is too little for: a push or a change to a
//! pull request goes through `capi`, which checks the person's words, and what throws uncommitted
//! work away is the person's own to run.

use super::hook_bash::{NO_WAIT, REFUSED, substitutes};
use super::hook_shell::{Call, calls, program};

const LANDS: &str = "Refused: pushes and changes to a PR go through `capi`, which checks that the person \
said so. `capi task pr` pushes a task's work, `capi captain open-pr` opens a PR from their branch, \
`capi captain ready-pr` sends a PR out for review, what is not pushed yet with it, `capi captain pr` \
approves, merges, closes, labels or comments. For anything else, a push of their \
own branch too, give the person the command in its own ```bash block. Do not try it another way.";

const LOSES: &str = "Refused: this can throw away work of the person that is committed nowhere. Do \
not try it another way. To change the branch use `git switch <branch>`, to look at another one \
`git worktree add <new folder> <branch>`, which leaves their checkout as it is. If they asked for exactly this, give them the command in its \
own ```bash block and say in a few words what it deletes.";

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

const LOSING_GIT: &[&str] = &["restore", "rm", "checkout-index", "read-tree", "update-ref"];
/// Flags of git that take the next word.
const GIT_TAKES_WORD: &[&str] = &["-C", "-c", "--git-dir", "--work-tree", "--namespace"];

/// `gh` commands that change no pull request, release, repository or sign-in. A new issue or a job
/// run again is left to auto mode.
const GH_LOOKS: &[(&str, &[&str])] = &[
    (
        "pr",
        &["view", "list", "diff", "checks", "status", "checkout"],
    ),
    (
        "issue",
        &[
            "view", "list", "status", "create", "edit", "comment", "close", "reopen",
        ],
    ),
    (
        "run",
        &["view", "list", "watch", "download", "rerun", "cancel"],
    ),
    ("workflow", &["view", "list", "run"]),
    ("release", &["view", "list", "download"]),
    ("repo", &["view", "list", "clone"]),
    ("auth", &["status"]),
];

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
        ["git", args @ ..] => git(args),
        ["rm", args @ ..] => (!only_made_again(args)).then_some(TRASH),
        ["patch", args @ ..] => (args.contains(&"--reverse")
            || flags(args, "pdirBDzFVYg").contains('R'))
        .then_some(LOSES),
        ["gh", args @ ..] => (!gh_looks(args)).then_some(LANDS),
        _ => None,
    }
}

/// The one-letter flags in `args`, `-qf` as well as `-q -f`; the rest of a word behind one of
/// `takes` is its value (`-bfix`).
fn flags(args: &[&str], takes: &str) -> String {
    args.iter()
        .take_while(|w| **w != "--")
        .filter_map(|w| w.strip_prefix('-').filter(|f| !f.starts_with('-')))
        .flat_map(|f| {
            let value = f.find(|c| takes.contains(c));
            f.chars().take(value.map_or(usize::MAX, |at| at + 1))
        })
        .collect()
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

fn git(args: &[&str]) -> Option<&'static str> {
    let mut args = args.iter().copied();
    let sub = loop {
        let word = args.next()?;
        if GIT_TAKES_WORD.contains(&word) {
            args.next();
        } else if !word.starts_with('-') {
            break word;
        }
    };
    let rest: Vec<&str> = args.collect();
    let long = |names: &[&str]| rest.iter().any(|w| names.contains(w));
    let short = |letters: &str, takes: &str| flags(&rest, takes).contains(|c| letters.contains(c));
    let first = rest.first().copied();
    if matches!(sub, "push" | "send-pack") || (sub == "subtree" && first == Some("push")) {
        return Some(LANDS);
    }
    let force = long(&["--force"]);
    let loses = LOSING_GIT.contains(&sub)
        || match sub {
            // `git checkout a.js` puts the file back, and only git knows a file from a branch.
            "checkout" => {
                let to_branch = long(&["--track", "--detach"]) || short("btd", "bB");
                !to_branch || force || short("f", "bB")
            }
            "clean" => !(long(&["--dry-run"]) || short("n", "e")),
            // The files and what is staged stay as they are.
            "reset" => !long(&["--soft"]) || long(&["--hard", "--merge", "--keep"]),
            "apply" => long(&["--reverse"]) || short("R", "pC"),
            "switch" => {
                force || long(&["--discard-changes", "--force-create"]) || short("fC", "cC")
            }
            "branch" => force || short("DfMC", "u"),
            "worktree" => first == Some("remove") && (force || short("f", "")),
            "stash" => !matches!(first, Some("list" | "show")),
            "reflog" => matches!(first, Some("expire" | "delete")),
            _ => false,
        };
    loses.then_some(LOSES)
}

fn gh_looks(args: &[&str]) -> bool {
    match args {
        [] | ["search" | "status" | "browse" | "--version" | "help", ..] => true,
        // `gh api` posts as soon as it is given a field.
        ["api", rest @ ..] => !rest.iter().any(|w| {
            w.starts_with("-X")
                || w.starts_with("-f")
                || w.starts_with("-F")
                || ["--method", "--field", "--raw-field", "--input"]
                    .iter()
                    .any(|f| w.starts_with(f))
        }),
        [group, verb, ..] => GH_LOOKS
            .iter()
            .any(|(g, verbs)| g == group && verbs.contains(verb)),
        [_] => true,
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

    #[test]
    fn pushes_and_pull_requests_go_through_capi() {
        for cmd in [
            "git push",
            "git -C /r push origin HEAD",
            "git -c user.name=x --no-pager push -u origin dev",
            "cd /r && (GIT_EDITOR=true git push origin main)",
            "if true; then /usr/bin/git push; fi",
            "bash -lc 'cd /r && git push'",
            "timeout 60 git push",
            "echo main | xargs -n 1 git push origin",
            "out=$(git push origin HEAD 2>&1); echo \"$out\"",
            "GIT_SSH_COMMAND=\"ssh -i ~/.ssh/k\" git push",
            "git -C \"/Users/l/My Repos/app\" push",
            "git \\\n  push origin main",
            "git push>/dev/null",
            "bash -ec 'git push'",
            "bash <<EOF\ngit push\nEOF",
            "git subtree push --prefix=x origin main",
            "url=$(gh pr create --fill)",
            "GH_TOKEN=\"$(gh auth token)\" gh pr merge 1",
            "gh pr merge 12",
            "gh pr create --fill",
            "gh api -X PUT repos/a/b/pulls/1/merge",
            "gh api repos/a/b/issues -f title=x",
            "gh release delete v1",
        ] {
            assert_eq!(refusal(cmd), Some(LANDS), "{cmd}");
        }
    }

    #[test]
    fn uncommitted_work_is_not_thrown_away() {
        for cmd in [
            "git reset --hard",
            "git checkout -- src/a.rs",
            "git checkout .",
            "git checkout a.js",
            "git checkout HEAD a.js",
            "git diff | git apply -R",
            "sh -c 'git reset --hard'",
            "git switch --discard-changes main",
            "git stash",
            "git clean -fd",
            "git worktree remove --force /r/x",
            "git worktree remove -ff /r/x",
            "git -C '/Users/l/My Repos/app' reset --hard",
            "git switch -qf main",
            "git switch --force-create dev main",
            "git checkout --track -qf origin/dev",
            "git checkout -qb x -f",
            "git branch -qD dev",
            "git branch -C main dev",
            "git diff | patch -p1 -R",
            "git update-ref -d refs/stash",
            "git reflog expire --expire=now --all",
            "eval 'git reset --hard'",
            "nice -n 5 git reset --hard",
            "sudo git reset --hard",
        ] {
            assert_eq!(refusal(cmd), Some(LOSES), "{cmd}");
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

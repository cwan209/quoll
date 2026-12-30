//! `capi hook PreToolUse --plain-bash --free`: Quoll's chat agent runs commands on the person's
//! computer itself (Luke 12/29: "Captain应该能做一些不需要创建task的小事"). Claude's auto mode judges each
//! one. Refused here is only what a model's judgement is too little for: a push or a change to a
//! pull request goes through `capi`, which checks the person's words, and what throws uncommitted
//! work away is the person's own to run.

use super::hook_bash::{NO_WAIT, REFUSED, parts, substitutes};

const LANDS: &str = "Refused: pushes and changes to a PR go through `capi`, which checks that the person \
said so. `capi task pr` pushes a task's work, `capi captain open-pr` opens a PR from their branch, \
`capi captain pr` approves, merges, closes, labels or comments. For anything else, a push of their \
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

const LOSING_GIT: &[&str] = &["clean", "restore", "rm"];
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

/// Words that stand before the program they run.
const BEFORE: &[&str] = &[
    "!", "builtin", "command", "do", "elif", "else", "env", "exec", "if", "nohup", "sudo", "then",
    "time", "timeout", "xargs", "until", "while",
];

/// Why the chat agent may not run `command`, or `None` to leave it to auto mode.
pub(super) fn refusal(command: &str) -> Option<&'static str> {
    if command.contains("CAPTAIN_") || command.contains("user.key") {
        return Some(IDENTITY);
    }
    let parts = parts(command);
    let calls: Vec<Vec<&str>> = parts.iter().map(|p| call(p)).collect();
    let capi = |c: &Vec<&str>| c.first().is_some_and(|n| matches!(*n, "capi" | "quoll"));
    // The text of a brief is where a stray backtick ran a command (#752).
    if calls.iter().any(capi) && substitutes(command) {
        return Some(REFUSED);
    }
    calls.iter().find_map(|words| match words.as_slice() {
        ["capi" | "quoll", "wait", ..] => Some(NO_WAIT),
        ["git", args @ ..] => git(args),
        ["rm", args @ ..] => (!only_made_again(args)).then_some(TRASH),
        // `call` took the quotes off the ends of the words.
        ["sh" | "bash" | "zsh", args @ ..] => {
            let mut inner = args.iter().copied();
            inner
                .any(|w| w == "-c" || w == "-lc")
                .then(|| refusal(&inner.collect::<Vec<_>>().join(" ")))?
        }
        ["gh", args @ ..] => (!gh_looks(args)).then_some(LANDS),
        _ => None,
    })
}

/// The program (its name without the directory) and its arguments.
fn call(part: &str) -> Vec<&str> {
    let mut wrapped = false;
    let mut words: Vec<&str> = part
        .split_whitespace()
        .map(|w| w.trim_start_matches(['(', '{']))
        .skip_while(|w| {
            // `timeout 60 git push`, `xargs -n 1 git push`: what stands behind a wrapper is its own.
            let before = BEFORE.contains(w);
            wrapped |= before;
            w.is_empty()
                || before
                || is_assignment(w)
                || (wrapped && w.starts_with(|c: char| c == '-' || c.is_ascii_digit()))
        })
        .map(|w| w.trim_matches(['"', '\'', ')']))
        .collect();
    if let Some(name) = words.first_mut() {
        *name = name.rsplit('/').next().unwrap_or(name);
    }
    words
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

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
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
    let has = |flags: &[&str]| rest.iter().any(|w| flags.contains(w));
    if matches!(sub, "push" | "send-pack") {
        return Some(LANDS);
    }
    let loses = LOSING_GIT.contains(&sub)
        || match sub {
            // `git checkout a.js` puts the file back, and only git knows a file from a branch.
            "checkout" => !has(&["-b", "--track", "--detach"]) || has(&["-f", "--force"]),
            // The files and what is staged stay as they are.
            "reset" => !has(&["--soft"]) || has(&["--hard", "--merge", "--keep"]),
            "apply" => has(&["-R", "--reverse"]),
            "switch" => has(&["-f", "--force", "--discard-changes", "-C"]),
            "branch" => has(&["-D", "-f", "--force", "-M"]),
            "worktree" => rest.first() == Some(&"remove") && has(&["-f", "--force"]),
            "stash" => !matches!(rest.first(), Some(&("list" | "show"))),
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

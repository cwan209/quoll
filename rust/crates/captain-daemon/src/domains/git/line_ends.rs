//! Files with Windows line ends that were committed before `.gitattributes` asked for others are
//! "modified" as soon as git looks at them, and stay so after a checkout. Nobody changed them, but
//! every merge that touches one was refused, and nothing could land in the person's checkout
//! (exploratory test, 12/29).

use std::path::Path;

use super::cmd::{GitOptions, git};

/// Has git note in the index of `cwd` which files are, byte for byte, what was committed. No file
/// changes. A git older than 2.41 can't look without the attributes, and then nothing is noted.
pub(super) async fn settle(cwd: &Path, opts: &GitOptions) {
    let empty = ["hash-object", "-t", "tree", "/dev/null"];
    let empty = Box::pin(git(cwd, &empty, opts)).await;
    let none = format!("--attr-source={}", empty.stdout.trim());
    let look = [
        &none,
        "update-index",
        "-q",
        "--force-write-index",
        "--refresh",
    ];
    // It fails when some files did change; the others are noted all the same.
    Box::pin(git(cwd, &look, opts)).await;
}

/// Merges as if every version had the line ends that the attributes ask for.
pub(super) const ALIKE: &str = "merge.renormalize=true";

/// Whether some of `files` have Windows line ends in only one or two of what a merge of `from` into
/// HEAD compares. Each agent's `git add` changes the line ends of the whole file, so two of them
/// that edited different lines, or none, conflicted in all of it. Not asked of every merge:
/// [`ALIKE`] runs the filters of each file, and Git LFS downloads.
pub(super) async fn differ(cwd: &Path, from: &str, files: &[String], opts: &GitOptions) -> bool {
    let base = Box::pin(git(cwd, &["merge-base", "HEAD", from], opts)).await;
    let mut with = Vec::new();
    for rev in ["HEAD", from, base.stdout.trim()] {
        let look = [
            "--literal-pathspecs",
            "grep",
            "-l",
            "-z",
            "-e",
            "\r",
            rev,
            "--",
        ];
        let look: Vec<&str> = look
            .into_iter()
            .chain(files.iter().map(String::as_str))
            .collect();
        let found = Box::pin(git(cwd, &look, opts)).await;
        // 1: in none of them.
        if found.code > 1 || rev.is_empty() {
            return false;
        }
        let names = found.stdout.split('\0');
        let names = names.filter_map(|f| Some(f.strip_prefix(rev)?.strip_prefix(':')?.to_owned()));
        with.push(names.collect::<Vec<String>>());
    }
    with.windows(2).any(|w| w[0] != w[1])
}

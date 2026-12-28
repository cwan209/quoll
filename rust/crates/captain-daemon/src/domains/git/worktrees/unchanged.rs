//! Files that only look changed. Git's index holds when each file was written; a file written in the
//! same second as the index is read again all the same. Quoll looks with the filters off, since an
//! agent can set one, so a file that git-crypt or LFS had just written counted as uncommitted work
//! for good, and its task could not be deleted (exploratory test, 12/28). The index knows the time to
//! the nanosecond: a file that is still as it says there is the one that git put or read there.

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;

use super::Worktrees;

/// More than these are no matter of one second.
const MOST: usize = 1000;
const BATCH: usize = 200;

/// Whether `noted`, an entry of `git ls-files --debug`, is the file as it is now.
fn is_as_noted(noted: &str, now: &std::fs::Metadata) -> bool {
    let of = |name: &str| {
        let at = noted.split([' ', '\n', '\t']).skip_while(|w| *w != name);
        at.skip(1).find(|w| !w.is_empty())
    };
    let time = |s: i64, ns: i64| format!("{s}:{ns}");
    // The index has room for 32 bits of these.
    let low = |n: u64| (n & u64::from(u32::MAX)).to_string();
    now.is_file()
        && now.mtime_nsec() != 0
        && of("mtime:") == Some(&time(now.mtime(), now.mtime_nsec()))
        && of("ctime:") == Some(&time(now.ctime(), now.ctime_nsec()))
        && of("ino:") == Some(&low(now.ino()))
        && of("size:") == Some(&low(now.size()))
}

/// The entries of `git ls-files --debug -z`: a name, then what the index notes of it.
fn entries(out: &str) -> Vec<(&str, &str)> {
    let mut parts = out.split('\0');
    let mut name = parts.next().unwrap_or_default();
    let mut found = Vec::new();
    for part in parts {
        // The next name follows the last line, which has the flags.
        let end = part.find("flags:").and_then(|f| {
            let line = part.get(f..)?.find('\n')?;
            Some(f + line + 1)
        });
        let (noted, next) = part.split_at(end.unwrap_or(part.len()));
        found.push((name, noted));
        name = next;
    }
    found
}

impl Worktrees {
    /// Those of `modified` in the worktree at `path` that nobody has touched since git did.
    pub(super) async fn untouched(&self, path: &Path, modified: &[String]) -> HashSet<String> {
        let mut same = HashSet::new();
        if modified.len() > MOST {
            return same;
        }
        for batch in modified.chunks(BATCH) {
            let mut args = vec!["--literal-pathspecs", "ls-files", "--debug", "-z", "--"];
            args.extend(batch.iter().map(String::as_str));
            let out = self.raw(path, &args).await;
            for (name, noted) in entries(&out.stdout) {
                let now = std::fs::symlink_metadata(path.join(name));
                if now.is_ok_and(|now| is_as_noted(noted, &now)) {
                    same.insert(name.to_owned());
                }
            }
        }
        same
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::fx;
    use super::*;
    use crate::testkit::{create, sh_git};
    use serde_json::json;

    /// Written and committed within one second, as an agent's script does.
    #[tokio::test]
    async fn a_filtered_file_counts_as_changed_only_once_it_is() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        sh_git(&ws, &["config", "filter.up.clean", "tr a-z A-Z"]);
        sh_git(&ws, &["config", "filter.up.smudge", "tr A-Z a-z"]);
        let t = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        let p = Path::new(&w.path);
        std::fs::write(p.join(".gitattributes"), "*.up filter=up\n").unwrap();
        for name in ["a.up", "b c.up", "数据.up"] {
            std::fs::write(p.join(name), "hello\n").unwrap();
        }
        sh_git(p, &["add", "-A"]);
        sh_git(p, &["commit", "-q", "-m", "filtered"]);
        assert_eq!(f.wt.dirty_files(p).await.unwrap(), Vec::<String>::new());

        std::fs::write(p.join("b c.up"), "other\n").unwrap();
        assert_eq!(f.wt.dirty_files(p).await.unwrap(), ["b c.up"]);
        std::fs::remove_file(p.join("a.up")).unwrap();
        assert_eq!(f.wt.dirty_files(p).await.unwrap(), ["a.up", "b c.up"]);
    }
}

//! Sign-ins that a repository's package manager settings take from the environment
//! (`npmAuthToken: "${NPM_TOKEN}"`). Agents and checks are not given the person's tokens, and a daemon
//! that launchd starts has none. npm and pnpm go on without; Yarn refuses every command, `yarn test`
//! too, so no task of such a repository could pass (exploratory test, 12/28). An empty one is enough
//! for all that needs no sign-in, packages from the cache among it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use captain_adapters::claude_code::launch::ENV_ALLOWLIST;

use crate::domains::verify::shell::verify_env;

const FILES: [&str; 3] = [".npmrc", ".yarnrc", ".yarnrc.yml"];

/// The names in `${NAME}`; one with a default of its own (`${NAME-}`) needs no help.
fn names(text: &str) -> impl Iterator<Item = &str> {
    text.split("${").skip(1).filter_map(|rest| {
        let (name, _) = rest.split_once('}')?;
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
        (!name.is_empty() && name.chars().all(plain)).then_some(name)
    })
}

/// Of the settings of the repository, at its top and in the folders right below, and the person's own:
/// what whoever gets no more than the usual part of `env` lacks, each empty.
pub(super) fn without_tokens(
    worktree: &Path,
    env: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let below = std::fs::read_dir(worktree).into_iter().flatten().flatten();
    let below = below.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    let below = below
        .map(|e| e.path())
        .filter(|p| !p.ends_with("node_modules"));
    let home = env.get("HOME").map(|h| Path::new(h).to_owned());
    let mut found = BTreeSet::new();
    for dir in [worktree.to_owned()].into_iter().chain(home).chain(below) {
        for text in FILES
            .iter()
            .filter_map(|f| std::fs::read_to_string(dir.join(f)).ok())
        {
            found.extend(names(&text).map(str::to_owned));
        }
    }
    let usual = verify_env(env);
    let there =
        |k: &str| usual.contains_key(k) || ENV_ALLOWLIST.contains(&k) || k.starts_with("CAPTAIN_");
    let lacks = found.into_iter().filter(|k| !there(k));
    lacks.map(|k| (k, String::new())).collect()
}

/// Puts `places` into `env`. An empty one is only for who has none: the person's setup keeps its token.
pub(crate) fn put(env: &mut BTreeMap<String, String>, places: Vec<(String, String)>) {
    for (k, v) in places {
        if v.is_empty() {
            env.entry(k).or_default();
        } else {
            env.insert(k, v);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn what_the_settings_name_and_nobody_has_is_empty() {
        let d = tempfile::tempdir().unwrap();
        let (home, repo) = (d.path().join("home"), d.path().join("repo"));
        for dir in [&home, &repo.join("web")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let write = |p: std::path::PathBuf, text: &str| std::fs::write(p, text).unwrap();
        write(home.join(".npmrc"), "//a/:_authToken=${OWN_TOKEN}\n");
        write(
            repo.join(".npmrc"),
            "cache=${HOME}/${TMPDIR}\n//b/:_authToken=${NPM_TOKEN}\n${CAPTAIN_TOKEN}",
        );
        write(
            repo.join("web/.yarnrc.yml"),
            "a: \"${ACME_AUTH}\"\nb: \"${B_TOKEN-}\"\nc: ${",
        );
        let env: BTreeMap<_, _> = [("HOME", home.to_str().unwrap()), ("NPM_TOKEN", "t")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into();
        let got = without_tokens(&repo, &env);
        let named: Vec<&str> = got.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(named, ["ACME_AUTH", "NPM_TOKEN", "OWN_TOKEN"]);
        assert!(got.iter().all(|(_, v)| v.is_empty()));
        let mut mine = env;
        put(&mut mine, got);
        assert_eq!(mine["NPM_TOKEN"], "t", "a setup of the person's keeps it");
        assert_eq!(mine["OWN_TOKEN"], "");
    }
}

//! A script of the person's in place of a page, for what only a tool of theirs can list. Quoll only
//! runs it: what it prints is data like a page's text, and no shell reads any of it.
//!
//! It has to say `NONE` when nothing goes on. Printing nothing is what a script does whose sign-in
//! ran out, and that must never pass for quiet.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use captain_protocol::{CaptainError, ErrorCode};
use regex::Regex;

use super::super::browser::session::Link;
use super::super::proc::{self, Output, Spec};
use super::page::{Page, Unseen};

/// The others wait for their turn meanwhile.
const WITHIN: Duration = Duration::from_secs(60);
/// More than a model is given to read: the rest would be left out without a word.
const MOST: usize = 40_000;
const DETAIL_CHARS: usize = 200;

static ADDRESS: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"https?://[^\s|<>"']+"#).ok());

/// The whole path of a program that can be run, or what is wrong with it.
pub fn checked(home: Option<&Path>, named: &str) -> Result<String, CaptainError> {
    let path = match (named.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => Path::new(named).to_path_buf(),
    };
    let no = |why: &str| {
        let what = format!("{} {why}", path.display());
        Err(CaptainError::new(ErrorCode::Validation, what))
    };
    if !path.is_absolute() {
        return no("is not a whole path");
    }
    match std::fs::metadata(&path) {
        Ok(m) if m.is_file() && m.permissions().mode() & 0o111 != 0 => {
            Ok(path.to_string_lossy().into_owned())
        }
        Ok(m) if m.is_file() => no("is not executable (chmod +x)"),
        _ => no("is no file; give the program alone, without arguments"),
    }
}

/// Whether `key` can be its argument. It was read from what others wrote: none that a program would
/// take for an option, or a careless script for more than a word.
pub fn takes(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('-')
        && key.len() <= 80
        && (key.chars()).all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '#'))
}

/// What it prints: all that goes on, or what it knows about `one`.
pub async fn run(path: &str, one: Option<&str>) -> Result<Page, Unseen> {
    let mut env = proc::host_env();
    env.retain(|k, _| !k.starts_with("CAPTAIN_"));
    let home = env.get("HOME").cloned().unwrap_or_default();
    let done = proc::run(Spec {
        program: path,
        args: one.map(str::to_owned).into_iter().collect(),
        cwd: Path::new(path).parent(),
        env,
        timeout: WITHIN,
        tail: MOST + 1,
        linger: Some(Duration::from_secs(1)),
        alone: true,
        ..Spec::default()
    })
    .await;
    read(done, &home)
}

/// Why it failed stands on a card: the person's own folder is `~` there, as everywhere they read it.
fn read(done: Output, home: &str) -> Result<Page, Unseen> {
    if done.code != 0 {
        let said = done.stderr.lines().map(str::trim).rfind(|l| !l.is_empty());
        return Err(Unseen::not_reached(match said {
            Some(said) if home.len() > 1 => {
                let said = said.replace(&format!("{home}/"), "~/");
                said.chars().take(DETAIL_CHARS).collect()
            }
            Some(said) => said.chars().take(DETAIL_CHARS).collect(),
            None => format!("exit code {}", done.code),
        }));
    }
    page(done.stdout)
}

/// What a script printed or a job handed in, as a page.
pub fn page(text: String) -> Result<Page, Unseen> {
    if text.trim().is_empty() {
        return Err(Unseen::not_reached("it said nothing, not even NONE"));
    }
    if text.len() > MOST {
        return Err(Unseen::not_reached(format!(
            "it said more than {MOST} bytes; it should say only what goes on now"
        )));
    }
    let mut links = Vec::new();
    if let Some(re) = &*ADDRESS {
        for line in text.lines() {
            links.extend(re.find_iter(line).map(|m| Link {
                text: line.chars().take(120).collect(),
                url: m.as_str().to_owned(),
            }));
        }
    }
    Ok(Page { text, links })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(dir: &Path, body: &str) -> String {
        let path = dir.join("s");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
        path.to_string_lossy().into_owned()
    }

    async fn says(body: &str, one: Option<&str>) -> Result<Page, String> {
        let dir = tempfile::tempdir().unwrap();
        run(&script(dir.path(), body), one)
            .await
            .map_err(|u| u.detail)
    }

    #[tokio::test]
    async fn only_a_script_that_says_so_is_quiet() {
        let page = says("echo 'INC1 | Pay fails | https://x.example/1'", None).await;
        let page = page.unwrap();
        assert_eq!(page.links[0].url, "https://x.example/1");
        assert_eq!(says("echo NONE", None).await.unwrap().text, "NONE\n");
        let nothing = says("exit 0", None).await.unwrap_err();
        assert!(nothing.contains("NONE"), "{nothing}");
        let out = says("echo INC1; echo 'sign in again' >&2; exit 3", None).await;
        assert_eq!(out.unwrap_err(), "sign in again");
        assert_eq!(says("exit 3", None).await.unwrap_err(), "exit code 3");
        let home = says("echo \"读不到 $HOME/jobs\" >&2; exit 1", None).await;
        assert_eq!(home.unwrap_err(), "读不到 ~/jobs");
        let long = says("yes INC1 | head -n 20000", None).await.unwrap_err();
        assert!(long.contains("more than"), "{long}");
    }

    #[tokio::test]
    async fn it_is_asked_about_one_by_its_number_alone() {
        let one = says("echo \"about $1\"", Some("INC1")).await.unwrap();
        assert_eq!(one.text, "about INC1\n");
        assert!(takes("INC0012345") && takes("#482"));
        for bad in ["", "--all", "$(id)", "a b", "#7;id"] {
            assert!(!takes(bad), "{bad}");
        }
    }

    #[test]
    fn a_path_that_cannot_be_run_is_refused_when_it_is_given() {
        let dir = tempfile::tempdir().unwrap();
        let path = script(dir.path(), "echo NONE");
        let home = Some(dir.path());
        assert_eq!(checked(home, "~/s").unwrap(), path);
        assert!(checked(home, "s").is_err());
        assert!(checked(home, &format!("{path} --all")).is_err());
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o644)).unwrap();
        assert!(checked(home, &path).is_err());
    }
}

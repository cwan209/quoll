//! The page a person sees when they open Quoll for the first time (`setup.get`): what is missing,
//! each with the button that gets it, and one button that starts (Luke 1/2, picture A). Without it a
//! colleague met an empty chat that did not say they were signed out or which folder it works in.

#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub mod view;

use std::path::Path;

use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;
use serde_json::Value;

use crate::views::settings::agents::{PROGRAMS, Program};
use crate::{t, tf};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Folder {
    pub path: String,
    pub repos: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Setup {
    pub needed: bool,
    pub workspace: Option<Folder>,
    pub fixed: bool,
    pub folders: Vec<Folder>,
    pub programs: Vec<Program>,
    /// What the chat can run on. The daemon says it: the page knows no program by name.
    pub chat: Vec<String>,
    pub restart: bool,
}

/// # Errors
/// The answer is not one this app knows.
pub fn parse(v: Value) -> Result<Setup, CaptainError> {
    serde_json::from_value(v).map_err(|e| {
        CaptainError::new(
            ErrorCode::Validation,
            tf!(
                "setup.get 的结果读不懂：{e}",
                "Cannot read the setup.get result: {e}"
            ),
        )
    })
}

/// How far a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Done,
    /// Nothing starts without it.
    Needed,
    /// It starts, but likely not as the person meant.
    Doubt,
}

/// What a button runs in the page's terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The program it is about, one of [`PROGRAMS`].
    pub of: String,
    pub button: &'static str,
    pub command: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub mark: Mark,
    pub title: String,
    pub note: String,
    pub step: Option<Step>,
}

const SIGNED_IN: &str = "signed_in";
const MISSING: &str = "missing";

fn name(program: &str) -> &str {
    PROGRAMS
        .iter()
        .find(|(id, ..)| *id == program)
        .map_or(program, |(_, name, _)| name)
}

/// How a program is installed and signed in to. None for one the page cannot help with.
fn commands(program: &str) -> Option<(&'static str, &'static str)> {
    match program {
        "claude" => Some((
            r#"curl -fsSL https://claude.ai/install.sh | bash && "$HOME/.local/bin/claude" auth login"#,
            "claude auth login",
        )),
        _ => None,
    }
}

fn step(of: &str, state: &str) -> Option<Step> {
    let (install, sign_in) = commands(of)?;
    let (button, command) = match state {
        SIGNED_IN => return None,
        MISSING => (t!("安装并登录", "Install and sign in"), install),
        _ => (t!("登录", "Sign in"), sign_in),
    };
    Some(Step {
        of: of.to_owned(),
        button,
        command,
    })
}

impl Setup {
    fn state(&self, program: &str) -> &str {
        self.programs
            .iter()
            .find(|p| p.program == program)
            .map_or("unknown", |p| p.state.as_str())
    }

    /// Whether one of the programs the chat runs on can be used. One that does not say counts: an
    /// old version must not lock the person out.
    #[must_use]
    pub fn signed_in(&self) -> bool {
        self.chat
            .iter()
            .any(|p| matches!(self.state(p), SIGNED_IN | "unknown"))
    }

    /// What the chat needs before it can run: nothing once one of its programs is signed in. What
    /// is fine is not listed, and `gh` is the person's own affair (Luke 1/2).
    #[must_use]
    pub fn gaps(&self) -> Vec<Line> {
        if self.signed_in() {
            return Vec::new();
        }
        let line = |p: &String| {
            let state = self.state(p);
            let note = if state == MISSING {
                t!("还没装", "Not installed yet")
            } else {
                t!(
                    "还没登录。会打开浏览器，用你自己的账号",
                    "Not signed in. Opens the browser, with your own account"
                )
            };
            Line {
                mark: Mark::Needed,
                title: name(p).to_owned(),
                note: note.to_owned(),
                step: step(p, state),
            }
        };
        self.chat.iter().map(line).collect()
    }

    /// The folder taken when the person chooses none.
    #[must_use]
    pub fn folder(&self) -> Option<&Folder> {
        self.workspace.as_ref().or_else(|| self.folders.first())
    }

    /// Whether the program a terminal was opened for is signed in now.
    #[must_use]
    pub fn done(&self, of: &str) -> bool {
        self.state(of) == SIGNED_IN
    }
}

/// `~/repos，里面有 12 个仓库`. `repos` is None for a folder the person just picked.
#[must_use]
pub fn folder_note(path: &str, repos: Option<usize>, home: Option<&Path>) -> String {
    let short = home
        .and_then(|h| Path::new(path).strip_prefix(h).ok())
        .map_or_else(|| path.to_owned(), |p| format!("~/{}", p.display()));
    match repos {
        None => short,
        Some(0) => tf!(
            "{short}，里面还没有仓库",
            "{short}, no repositories in it yet"
        ),
        Some(1) => tf!("{short}，里面有 1 个仓库", "{short}, 1 repository"),
        Some(n) => tf!("{short}，里面有 {n} 个仓库", "{short}, {n} repositories"),
    }
}

/// The folder is one repository, and Quoll then reaches no other: the one above it was meant.
#[must_use]
pub fn is_one_repo(path: &str) -> bool {
    Path::new(path).join(".git").exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn setup(claude: &str, codex: &str) -> Setup {
        parse(json!({
            "needed": true, "workspace": null, "fixed": false, "restart": false,
            "folders": [{"path": "/u/repos", "repos": 12}],
            "programs": [{"program": "claude", "state": claude}, {"program": "codex", "state": codex}],
            "chat": ["claude"], "github": "missing",
        }))
        .unwrap()
    }

    #[test]
    fn only_what_keeps_the_chat_from_running_is_listed() {
        let s = setup("signed_out", "signed_in");
        assert!(!s.signed_in(), "the chat cannot run on Codex");
        assert_eq!(s.gaps().len(), 1);
        assert!(s.done("codex") && !s.done("claude"));

        // Once the daemon says the chat runs on either, one is enough.
        let mut both = s;
        both.chat.push("codex".to_owned());
        assert!(both.signed_in() && both.gaps().is_empty());
        assert!(setup("unknown", "missing").gaps().is_empty());

        let install = setup("missing", "missing").gaps().remove(0).step.unwrap();
        assert!(install.command.contains("claude.ai/install.sh"));
    }

    #[test]
    fn one_repository_is_not_the_folder_of_all() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("shop/.git")).unwrap();
        assert!(!is_one_repo(&d.path().display().to_string()));
        assert!(is_one_repo(&d.path().join("shop").display().to_string()));
    }

    #[test]
    fn a_folder_reads_as_in_a_terminal() {
        let home = Some(Path::new("/u"));
        assert_eq!(
            folder_note("/u/repos", Some(12), home),
            "~/repos，里面有 12 个仓库"
        );
        assert_eq!(folder_note("/srv/code", None, home), "/srv/code");
    }
}

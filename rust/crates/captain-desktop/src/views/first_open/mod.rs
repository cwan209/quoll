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
    pub github: String,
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
    /// It starts without it.
    Later,
}

/// What a button runs in the page's terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The program it is about, `github` or one of [`PROGRAMS`].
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
        "github" => Some((
            "brew install gh && gh auth login || echo https://cli.github.com",
            "gh auth login",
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

    /// One line for each program the chat can run on; the others only where they are ready.
    #[must_use]
    pub fn agents(&self) -> Vec<Line> {
        let able = self.signed_in();
        let chat = self.chat.iter().map(|p| {
            let state = self.state(p);
            let note = match state {
                SIGNED_IN => t!("已登录", "Signed in"),
                MISSING => t!("还没装", "Not installed yet"),
                "signed_out" => t!(
                    "还没登录。会打开浏览器，用你自己的账号",
                    "Not signed in. Opens the browser, with your own account"
                ),
                _ => t!(
                    "装好了，没说登录没有",
                    "Installed; it did not say whether you are signed in"
                ),
            };
            Line {
                mark: match state {
                    SIGNED_IN | "unknown" => Mark::Done,
                    _ if able => Mark::Later,
                    _ => Mark::Needed,
                },
                title: name(p).to_owned(),
                note: note.to_owned(),
                step: step(p, state),
            }
        });
        let others = self
            .programs
            .iter()
            .filter(|p| !self.chat.contains(&p.program) && p.state == SIGNED_IN)
            .map(|p| Line {
                mark: Mark::Done,
                title: name(&p.program).to_owned(),
                note: t!(
                    "已登录，任务可以交给它，在设置里选",
                    "Signed in. It can take tasks: choose it in Settings"
                )
                .to_owned(),
                step: None,
            });
        chat.chain(others).collect()
    }

    #[must_use]
    pub fn github(&self) -> Line {
        let (mark, note) = match self.github.as_str() {
            SIGNED_IN => (
                Mark::Done,
                t!(
                    "已登录，做完能开 PR",
                    "Signed in: finished work can become a PR"
                ),
            ),
            MISSING => (
                Mark::Later,
                t!(
                    "没装 gh。可以先不装，只是开不了 PR",
                    "gh is not installed. You can start without it, but Quoll cannot open PRs"
                ),
            ),
            _ => (
                Mark::Later,
                t!(
                    "没登录。可以先不登，只是开不了 PR",
                    "Not signed in. You can start without it, but Quoll cannot open PRs"
                ),
            ),
        };
        Line {
            mark,
            title: "GitHub".to_owned(),
            note: note.to_owned(),
            step: step("github", &self.github),
        }
    }

    /// The folder taken when the person chooses none.
    #[must_use]
    pub fn folder(&self) -> Option<&Folder> {
        self.workspace.as_ref().or_else(|| self.folders.first())
    }

    /// Whether the program or `github` a terminal was opened for is signed in now.
    #[must_use]
    pub fn done(&self, of: &str) -> bool {
        let state = if of == "github" {
            self.github.as_str()
        } else {
            self.state(of)
        };
        state == SIGNED_IN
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn setup(claude: &str, codex: &str, github: &str) -> Setup {
        parse(json!({
            "needed": true, "workspace": null, "fixed": false, "restart": false,
            "folders": [{"path": "/u/repos", "repos": 12}],
            "programs": [{"program": "claude", "state": claude}, {"program": "codex", "state": codex}],
            "chat": ["claude"], "github": github,
        }))
        .unwrap()
    }

    #[test]
    fn only_what_the_chat_runs_on_is_needed() {
        let s = setup("signed_out", "signed_in", "signed_out");
        assert!(!s.signed_in(), "the chat cannot run on Codex");
        let marks = |s: &Setup| s.agents().iter().map(|l| l.mark).collect::<Vec<_>>();
        assert_eq!(marks(&s), [Mark::Needed, Mark::Done]);
        assert_eq!(s.github().mark, Mark::Later);

        // Once the daemon says the chat runs on either, one is enough.
        let mut both = s;
        both.chat.push("codex".to_owned());
        assert!(both.signed_in());
        assert_eq!(marks(&both), [Mark::Later, Mark::Done]);
    }

    #[test]
    fn each_gap_has_its_button_and_what_is_there_has_none() {
        let s = setup("missing", "missing", "signed_in");
        let agents = s.agents();
        assert_eq!(agents.len(), 1, "a program nobody has is not named");
        let install = agents[0].step.as_ref().unwrap();
        assert!(install.command.contains("claude.ai/install.sh"));
        assert_eq!(s.github().step, None);
        assert!(s.done("github") && !s.done("claude"));
        assert!(setup("unknown", "missing", "missing").signed_in());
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

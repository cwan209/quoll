use std::path::PathBuf;

use crate::no_tests::ran_no_tests;

/// A command that checks the code (tests, a linter, a build) as an agent starts or ends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckCall {
    /// Tells the calls of one run apart.
    pub key: String,
    /// Of a line that also edits files, only the checks.
    pub command: String,
    /// The directory it runs in and every path it names. It is about the task's files only if all
    /// of them are.
    pub places: Vec<PathBuf>,
    /// The checks alone, as a line whose exit code is theirs: what the daemon can run itself where the
    /// agent's own line hid how they ended. `None`: they cannot be told apart from the rest.
    pub again: Option<String>,
    /// Where the line starts.
    pub dir: PathBuf,
    /// There are tests among them, not only a linter or a build, and as far as it shows some ran.
    pub tests: bool,
    /// The same line changed files before the check, which so ran on the files it leaves.
    pub edits: bool,
    /// Whether the exit code of the line is about the checks: a pipe or a `;` hides theirs.
    pub sure: bool,
    pub stage: CheckStage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckStage {
    Starts,
    /// The call is over and the command runs on: how it ends comes later, in the session log
    /// (`Adapter::background_end`).
    GoesOn,
    Ended(CheckEnd),
}

impl CheckCall {
    /// The same call, now that the command has ended.
    #[must_use]
    pub fn ended(mut self, ok: bool, output: String) -> Self {
        let run = self.again.as_deref().unwrap_or(&self.command);
        self.tests = self.tests && !(ok && ran_no_tests(run, &output));
        self.stage = CheckStage::Ended(CheckEnd { ok, output });
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckEnd {
    pub ok: bool,
    /// What it printed.
    pub output: String,
}

/// How a command that went on in the background ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackgroundEnd {
    Exited {
        ok: bool,
        /// The file that holds what it printed.
        output: Option<PathBuf>,
    },
    /// It was stopped, or the log does not say how it ended.
    Unknown,
}

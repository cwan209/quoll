//! Which changed files nobody has to read line by line (Luke 12/31: a switch for boilerplate):
//! tests, styles, lock files and what a program wrote. No GPUI here.
//!
//! They fold into one line that says what they are. It never says that they need no look: a test
//! that checks the wrong thing is still wrong.

use super::model::ChangedFile;
use super::test_files::is_test;
use crate::tf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Test,
    Style,
    Lock,
    Generated,
}

const STYLES: [&str; 6] = ["css", "scss", "sass", "less", "styl", "pcss"];
/// Lock files that do not end in `.lock`.
const LOCKS: [&str; 8] = [
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "bun.lockb",
    "go.sum",
    "gradle.lockfile",
    "Package.resolved",
    "packages.lock.json",
];
const GENERATED_DIRS: [&str; 2] = ["generated", "__generated__"];
const GENERATED_ENDS: [&str; 10] = [
    ".pb.go",
    ".pb.rs",
    ".pb.cc",
    ".pb.h",
    "_pb2.py",
    "_pb2_grpc.py",
    ".g.dart",
    ".freezed.dart",
    ".min.js",
    ".min.css",
];
/// How many lines from its start a file says that a program wrote it.
const SAYS_SO: usize = 12;

/// `text`: its patch with the whole file in it, as the page has it.
#[must_use]
pub fn kind(path: &str, text: Option<&str>) -> Option<Kind> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    if ext == "lock" || LOCKS.contains(&name) {
        return Some(Kind::Lock);
    }
    let marked = |s: &str| s == "generated" || s == "gen";
    let generated = GENERATED_ENDS.iter().any(|end| name.ends_with(end))
        || path.split('/').any(|dir| GENERATED_DIRS.contains(&dir))
        // `schema.generated.ts`, `routeTree.gen.ts`
        || name.split('.').skip(1).any(marked)
        || text.is_some_and(says_generated);
    if generated {
        return Some(Kind::Generated);
    }
    if is_test(path) {
        return Some(Kind::Test);
    }
    STYLES.contains(&ext).then_some(Kind::Style)
}

/// The usual words at the top of a file that a program wrote.
fn says_generated(patch: &str) -> bool {
    let Some(at) = patch.lines().position(|l| l.starts_with("@@ ")) else {
        return false;
    };
    let mut lines = patch.lines().skip(at);
    // Further down, it is about something else.
    if !lines.next().is_some_and(starts_at_the_top) {
        return false;
    }
    lines
        .filter(|l| !l.starts_with('-'))
        .take(SAYS_SO)
        .any(|l| l.contains("@generated") || (l.contains("DO NOT EDIT") && l.contains("enerated")))
}

fn starts_at_the_top(hunk: &str) -> bool {
    let new = hunk.split_whitespace().nth(2).unwrap_or_default();
    new == "+1" || new.starts_with("+1,")
}

/// Whether a command of the repository's own checks runs tests, by its words: `pnpm test:unit`,
/// `cargo nextest run`. Not `npx tool@latest`.
#[must_use]
pub fn runs_tests(command: &str) -> bool {
    let words = command.split(|c: char| !c.is_ascii_alphanumeric());
    let tests = [
        "test", "tests", "pytest", "vitest", "jest", "nextest", "unittest", "rspec",
    ];
    words.into_iter().any(|w| tests.contains(&w))
}

/// What one line stands for: how many files of each kind, and how many lines changed in them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roll {
    of: Vec<(Kind, u64, u64)>,
    /// The tests ran and passed. False: they did not, or nobody knows.
    pub passed: bool,
}

impl Roll {
    pub fn add(&mut self, kind: Kind, file: &ChangedFile) {
        let lines = file.additions.unwrap_or(0) + file.deletions.unwrap_or(0);
        if let Some(one) = self.of.iter_mut().find(|(k, ..)| *k == kind) {
            one.1 += 1;
            one.2 += lines;
        } else {
            self.of.push((kind, 1, lines));
            self.of.sort_unstable();
        }
    }

    #[must_use]
    pub fn has_tests(&self) -> bool {
        self.of.iter().any(|(kind, ..)| *kind == Kind::Test)
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    #[must_use]
    pub fn lines(&self) -> u64 {
        self.of.iter().map(|(.., lines)| lines).sum()
    }

    /// `测试 2 个文件，34 行 · 样式 1 个文件，12 行`
    #[must_use]
    pub fn said(&self) -> String {
        let one = |(kind, files, lines): &(Kind, u64, u64)| match kind {
            Kind::Test if self.passed => tf!(
                "测试 {files} 个文件，{lines} 行，都通过了",
                "Tests: files {files}, lines {lines}, all passed"
            ),
            Kind::Test => tf!(
                "测试 {files} 个文件，{lines} 行",
                "Tests: files {files}, lines {lines}"
            ),
            Kind::Style => tf!(
                "样式 {files} 个文件，{lines} 行",
                "Styles: files {files}, lines {lines}"
            ),
            Kind::Lock => tf!(
                "依赖锁文件 {files} 个，{lines} 行",
                "Lock files: {files}, lines {lines}"
            ),
            Kind::Generated => tf!(
                "自动生成 {files} 个文件，{lines} 行",
                "Generated: files {files}, lines {lines}"
            ),
        };
        self.of.iter().map(one).collect::<Vec<_>>().join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_nobody_wrote_by_hand() {
        for (path, is) in [
            ("src/a_test.rs", Some(Kind::Test)),
            ("web/app.module.css", Some(Kind::Style)),
            ("Cargo.lock", Some(Kind::Lock)),
            ("web/pnpm-lock.yaml", Some(Kind::Lock)),
            ("api/user.pb.go", Some(Kind::Generated)),
            ("src/__generated__/schema.ts", Some(Kind::Generated)),
            ("src/routeTree.gen.ts", Some(Kind::Generated)),
            ("web/app.min.css", Some(Kind::Generated)),
            ("src/lock.rs", None),
            ("src/generated.rs", None),
            ("src/gen.rs", None),
            ("package.json", None),
        ] {
            assert_eq!(kind(path, None), is, "{path}");
        }
        let says = |hunk: &str| {
            let patch = format!(
                "--- a/x.go\n+++ b/x.go\n{hunk}\n // Code generated by x. DO NOT EDIT.\n-a\n+b\n"
            );
            kind("x.go", Some(&patch))
        };
        assert_eq!(says("@@ -1,3 +1,3 @@"), Some(Kind::Generated));
        assert_eq!(says("@@ -90,3 +90,3 @@"), None, "not at its top");
        let gone = "@@ -1,2 +1 @@\n-// @generated\n b\n";
        assert_eq!(
            kind("x.go", Some(gone)),
            None,
            "written by hand from now on"
        );
    }

    #[test]
    fn a_line_says_what_it_stands_for() {
        let mut roll = Roll::default();
        let file = |added| ChangedFile {
            additions: Some(added),
            deletions: Some(1),
            ..ChangedFile::default()
        };
        roll.add(Kind::Style, &file(11));
        roll.add(Kind::Test, &file(30));
        roll.add(Kind::Test, &file(2));
        assert_eq!(roll.said(), "测试 2 个文件，34 行 · 样式 1 个文件，12 行");
        assert_eq!(roll.lines(), 46);
        roll.passed = true;
        assert!(roll.said().starts_with("测试 2 个文件，34 行，都通过了 · "));
    }

    #[test]
    fn knows_a_command_that_runs_tests() {
        for (command, is) in [
            ("pnpm test:unit", true),
            ("cargo nextest run", true),
            ("make lint", false),
            ("npx tool@latest", false),
        ] {
            assert_eq!(runs_tests(command), is, "{command}");
        }
    }
}

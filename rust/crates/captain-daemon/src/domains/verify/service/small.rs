//! What a main task marked `verify tests` must look like to be finished on its tests alone. Six small
//! unrelated fixes waited two to five minutes for a verifier that found nothing (real Claude,
//! 12/28). The mark is the chat agent's guess from before the work; this looks at the work.

use std::path::Path;

use captain_core::Task;
use captain_protocol::CaptainError;

use super::Verify;
use super::by_tests::Work;
use crate::domains::code::service::parse_numstat;

/// Lines added and taken away, tests aside.
const MOST_LINES: u64 = 200;

/// Parts of a file's path that name something dear to get wrong.
const DEAR: [&str; 22] = [
    "auth",
    "login",
    "signin",
    "signup",
    "session",
    "password",
    "passwd",
    "secret",
    "token",
    "crypto",
    "permission",
    "role",
    "acl",
    "payment",
    "billing",
    "invoice",
    "checkout",
    "migration",
    "migrate",
    "deploy",
    "workflow",
    "backup",
];

const TEST_DIRS: [&str; 5] = ["test", "tests", "__tests__", "e2e", "spec"];

fn is_test(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut parts: Vec<&str> = lower.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    parts.iter().any(|d| TEST_DIRS.contains(d))
        || ["test_", "tests_"].iter().any(|w| stem.starts_with(w))
        || ["_test", "_tests", "_spec", ".test", ".spec"]
            .iter()
            .any(|w| stem.ends_with(w))
        || matches!(stem, "test" | "tests")
        || ["Test.", "Tests.", "TestCase.", "Spec."]
            .iter()
            .any(|w| path.contains(w))
}

fn is_dear(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    DEAR.iter().any(|w| lower.contains(w))
}

/// `files`: what changed, with the lines added and taken away. Tests that lost lines pass because of
/// that, maybe: one deleted counted as one brought along (exploratory TQ151, 12/28).
fn is_small(files: &[(String, u64, u64)]) -> bool {
    let (tests, rest): (Vec<_>, Vec<_>) = files.iter().partition(|(f, ..)| is_test(f));
    tests.iter().any(|(_, added, gone)| added > gone)
        && tests.iter().all(|(_, added, gone)| added >= gone)
        && rest.iter().map(|(_, a, g)| a + g).sum::<u64>() <= MOST_LINES
        && !rest.iter().any(|(f, ..)| is_dear(f))
}

impl Verify {
    /// True for a subtask, which the whole's check at the end sees again.
    pub(super) async fn small_enough(&self, work: &Work<'_>) -> Result<bool, CaptainError> {
        let task: &Task = work.task;
        if task.parent_id.is_some() {
            return Ok(true);
        }
        let Some(own) = work.own.filter(|o| o.landed.is_empty()) else {
            return Ok(false);
        };
        if self.is_split(&task.id)? {
            return Ok(false);
        }
        let changed = self
            .worktrees
            .numstat(Path::new(work.place.path()), &own.base)
            .await;
        let files: Vec<(String, u64, u64)> = parse_numstat(&changed.unwrap_or_default())
            .into_iter()
            .map(|(f, (added, gone, binary))| {
                let of_tests = is_test(&f);
                match binary {
                    // A recorded picture tests nothing by itself.
                    true if of_tests => (f, 0, 0),
                    true => (f, MOST_LINES + 1, 0),
                    false => (f, added, gone),
                }
            })
            .collect();
        Ok(is_small(&files))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small(files: &[(&str, u64)]) -> bool {
        is_small(
            &files
                .iter()
                .map(|(f, n)| ((*f).to_owned(), *n, 0))
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn small_work_that_brought_a_test() {
        assert!(small(&[
            ("hc/api/views.py", 40),
            ("hc/api/tests/test_list.py", 500)
        ]));
        assert!(small(&[("src/slug.ts", 10), ("src/slug.test.ts", 30)]));
        assert!(small(&[("pkg/date.go", 10), ("pkg/date_test.go", 30)]));
        assert!(small(&[("src/Cart.java", 10), ("src/CartTest.java", 30)]));
        assert!(!small(&[("a.py", 1), ("src/latest.py", 40)]), "no test");
        assert!(!small(&[]));
        assert!(!small(&[("a.py", 201), ("test_a.py", 1)]));
        assert!(!small(&[("a.py", 150), ("b.py", 60), ("test_a.py", 1)]));
    }

    #[test]
    fn tests_that_were_taken_away_bring_none() {
        let with = |tests: &[(&str, u64, u64)]| {
            let all = [("a.py", 3, 1)].iter().chain(tests);
            is_small(
                &all.map(|(f, a, g)| ((*f).to_owned(), *a, *g))
                    .collect::<Vec<_>>(),
            )
        };
        assert!(with(&[("test_a.py", 9, 2)]));
        assert!(with(&[("test_a.py", 9, 0), ("test_b.py", 1, 1)]));
        assert!(!with(&[("test_a.py", 0, 12)]), "deleted");
        assert!(!with(&[("test_a.py", 1, 1)]), "another expectation only");
        assert!(!with(&[("test_a.py", 9, 0), ("test_b.py", 0, 12)]));
    }

    #[test]
    fn what_is_dear_to_get_wrong_is_checked() {
        for f in [
            "app/auth/views.py",
            "src/LoginForm.tsx",
            "db/migrations/0042_add.sql",
            ".github/workflows/ci.yml",
            "billing/total.rb",
        ] {
            assert!(!small(&[(f, 3), ("tests/x.py", 9)]), "{f}");
        }
        assert!(
            small(&[("a.py", 3), ("tests/test_login.py", 9)]),
            "a test of it only"
        );
    }
}

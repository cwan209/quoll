//! A check that wants a variable of the person's shell (`STRIPE_TEST_KEY`). It passes in their
//! terminal and fails in every task: agents and checks get only the usual ones, because others can be
//! secrets. The card said "`STRIPE_TEST_KEY` is not set", which in that terminal it is (exploratory
//! test, 12/28). Under launchd the daemon has no such variable itself, so the output has to tell.

use crate::domains::verify::shell::verify_env;
use std::collections::BTreeMap;

/// Said of a variable wherever they stand.
const UNSET: [&str; 6] = [
    "is not set",
    "isn't set",
    "not been set",
    "must be set",
    "unbound variable",
    "keyerror",
];
/// Also said of a constant of the code, unless the line speaks of the environment.
const ABSENT: [&str; 6] = [
    "missing",
    "undefined",
    "not defined",
    "not found",
    "required",
    "unset",
];
const ENVIRONMENT: [&str; 5] = ["environment", "env var", "env.", "environ", "env["];

/// The first variable that `output` says is not there, and that checks do not get.
fn wanted<'a>(output: &'a str, host: &BTreeMap<String, String>) -> Option<&'a str> {
    let given = verify_env(host);
    output.lines().find_map(|line| {
        let low = line.to_lowercase();
        let says = |all: &[&str]| all.iter().any(|p| low.contains(p));
        if !(says(&UNSET) || (says(&ABSENT) && says(&ENVIRONMENT))) {
            return None;
        }
        line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .find(|w| is_name(w) && !given.contains_key(*w))
    })
}

fn is_name(word: &str) -> bool {
    word.trim_matches('_').contains('_')
        && word.starts_with(|c: char| c.is_ascii_uppercase())
        && !word.contains(|c: char| c.is_ascii_lowercase())
}

/// Why a check may have failed, and what helps.
pub(super) fn only_in_the_shell(output: &str, host: &BTreeMap<String, String>) -> Option<String> {
    let name = wanted(output, host)?;
    Some(format!(
        "If `{name}` is set in the person's terminal: Quoll does not hand the variables of their shell to agents and checks, since they can be secrets. Tests get it from a settings file that they read and git ignores, such as `.env`, once the repository lists that file in `.worktreeinclude`; Quoll then checks again by itself."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_that_is_not_there_is_named() {
        let host = BTreeMap::from([("JAVA_HOME".to_owned(), "/jdk".to_owned())]);
        for says in [
            "ok 1\nError: STRIPE_TEST_KEY is not set",
            "KeyError: 'STRIPE_TEST_KEY'",
            "check.sh: line 1: STRIPE_TEST_KEY: unbound variable",
            "Missing required environment variable: STRIPE_TEST_KEY",
            "Environment variable not found: STRIPE_TEST_KEY.",
            "TypeError: process.env.STRIPE_TEST_KEY is undefined",
        ] {
            assert_eq!(wanted(says, &host), Some("STRIPE_TEST_KEY"), "{says}");
        }
        for other in [
            "ReferenceError: MAX_ITEMS is not defined",
            "JAVA_HOME is not set",
            "the total is not set",
            "PORT is not set",
            "STRIPE_TEST_KEY: 3 tests failed",
            "",
        ] {
            assert_eq!(wanted(other, &host), None, "{other}");
        }
    }
}

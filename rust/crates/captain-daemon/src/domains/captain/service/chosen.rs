//! What a task decided that the person never said, in the news that it is done: they hear it with the PR,
//! not when they have merged it (Luke 1/2, picture "PR list": 替你定的：券不过期). The app shows all of them
//! again at the merge.

use captain_core::Core;
use captain_core::domains::tasks::Choice;
use captain_protocol::CaptainError;

/// More would be read by nobody in a line under a PR.
const NAMED: usize = 3;

fn words(all: &[Choice]) -> String {
    if all.is_empty() {
        return String::new();
    }
    let named = all.iter().take(NAMED);
    let named: Vec<String> = named
        .map(|c| format!("\"{}\" (or: \"{}\")", c.what, c.instead))
        .collect();
    let more = match all.len().saturating_sub(NAMED) {
        0 => String::new(),
        n => format!("; and {n} more, which the app shows before the merge"),
    };
    format!(
        "\nDecided by its agent, without the person: {}{more}. Name them in one short line indented under its PR, in the person's words (in Chinese \"替你定的：…\"). Ask nothing about them, and do not say that these are all.",
        named.join("; ")
    )
}

pub(super) fn told(c: &Core, task_id: &str) -> Result<String, CaptainError> {
    Ok(words(&c.task_choices(task_id)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(what: &str) -> Choice {
        Choice {
            task_id: "t_1".into(),
            path: "a.ts".into(),
            line: 1,
            text: String::new(),
            what: what.into(),
            instead: "the other".into(),
        }
    }

    #[test]
    fn the_first_few_are_named_and_the_rest_counted() {
        assert_eq!(words(&[]), "");
        let one = words(&[choice("Vouchers never expire")]);
        assert!(
            one.contains("\"Vouchers never expire\" (or: \"the other\"). Name"),
            "{one}"
        );
        let five = words(&["a", "b", "c", "d", "e"].map(choice));
        assert!(five.contains("\"c\"") && !five.contains("\"d\""), "{five}");
        assert!(five.contains("and 2 more"), "{five}");
    }
}

//! What the result page of a main task with subtasks says besides what was made: it is the first
//! page of that task, from its approved plan to its end (Luke 12/31). Its subtasks are not listed:
//! the sidebar has them, with their PRs.

use crate::store::model::{Data, Node};
use crate::views::sidebar::rollup::Rollup;
use crate::views::status::{Status, done_of};
use crate::views::task::detail::for_the_person;
use crate::{t, tf};

use super::model::first_line;
use super::words::{SHORT, split};

/// `还剩 3 个子任务`, while that says where the work is.
#[must_use]
pub fn left(d: &Data, n: &Node) -> Option<String> {
    // A check that did not pass says more, and so does work that stands still.
    let going = matches!(
        Rollup::new(d).status(d, n),
        Status::NeedsYou | Status::Running | Status::Idle | Status::Todo | Status::Preparing
    );
    if !going || n.verdict.is_some() {
        return None;
    }
    let (done, total) = done_of(d, n)?;
    match total.saturating_sub(done) {
        0 => None,
        1 => Some(t!("还剩 1 个子任务", "1 subtask left").to_owned()),
        left => Some(tf!("还剩 {left} 个子任务", "{left} subtasks left")),
    }
}

/// Whether an agent's closing words fit under the headline, before what was made. Longer ones
/// would push that out of sight.
#[must_use]
pub fn leads(words: &str) -> bool {
    split(words).0.chars().count() <= SHORT
}

/// What the task is for, in the words its brief starts with.
#[must_use]
pub fn goal(n: &Node) -> Option<String> {
    first_line(for_the_person(&n.brief))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::{Badges, Verdict};

    fn data(states: &[&str]) -> Data {
        let total = u32::try_from(states.len()).unwrap();
        let root = Node {
            id: "r".into(),
            display_state: "running".into(),
            badges: Badges {
                total,
                ..Badges::default()
            },
            ..Node::default()
        };
        let part = |(i, state): (usize, &&str)| Node {
            id: format!("p{i}"),
            parent_id: Some("r".into()),
            display_state: (*state).to_owned(),
            ..Node::default()
        };
        Data {
            nodes: std::iter::once(root)
                .chain(states.iter().enumerate().map(part))
                .collect(),
            ..Data::default()
        }
    }

    #[test]
    fn it_counts_what_is_left_without_what_was_cancelled() {
        let says = |states: &[&str]| {
            let d = data(states);
            left(&d, &d.nodes[0])
        };
        assert_eq!(
            says(&["done", "running", "todo", "cancelled"]).as_deref(),
            Some("还剩 2 个子任务")
        );
        assert_eq!(says(&["done", "todo"]).as_deref(), Some("还剩 1 个子任务"));
        assert_eq!(says(&["done", "done"]), None);
    }

    #[test]
    fn a_failed_check_or_a_pause_is_said_instead() {
        let mut d = data(&["done", "todo"]);
        d.nodes[0].verdict = Some(Verdict::default());
        assert_eq!(left(&d, &d.nodes[0]), None);
        d.nodes[0].verdict = None;
        d.nodes[0].display_state = "blocked".into();
        assert_eq!(left(&d, &d.nodes[0]), None);
    }

    #[test]
    fn the_goal_is_the_first_sentence_for_the_person() {
        let brief =
            "## 目标\n\n勾了「记住我」**7 天**不用再登录。\n\n别的\n\n## For the agent\n用 `x`";
        let n = Node {
            brief: brief.into(),
            ..Node::default()
        };
        assert_eq!(goal(&n).as_deref(), Some("勾了「记住我」7 天不用再登录。"));
        let only_agents = Node {
            brief: "## For the agent\n用 `x`".into(),
            ..Node::default()
        };
        assert_eq!(goal(&only_agents), None);
    }
}

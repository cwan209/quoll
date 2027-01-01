//! The result on a task's page is what its agent wrote when it finished. Then the person printed one,
//! liked it and asked for a date on it; a subtask brought the date, and the page still said that
//! nobody had seen one on paper, and nothing of a date (real Claude, 1/1). The leader is not woken for
//! that: it does not know what the person said, and reads its whole conversation again. Quoll does
//! know, and is told at the moment it writes to them anyway.

use std::sync::Arc;

use captain_core::domains::tasks::TaskTreeParams;
use captain_core::{Core, RunListParams, RunRole};
use captain_protocol::CaptainError;

use super::Captain;
use crate::clock::ms_from_iso;
use crate::domains::report::result::TaskReply;
use crate::domains::text::utf16_prefix;

/// What an agent begins a line with that only the person can do or look at.
const LEFT: &str = "🙋";
const MOST_CHARS: usize = 1500;

/// A worker began below the task after `at`.
fn worked_since(c: &Core, task_id: &str, at: &str) -> Result<bool, CaptainError> {
    let at = ms_from_iso(at);
    let tree = c.task_tree(&TaskTreeParams {
        root_id: Some(task_id.to_owned()),
        ..TaskTreeParams::default()
    })?;
    for n in tree.nodes {
        let runs = c.run_list(&RunListParams {
            task_id: Some(n.task.id),
            limit: Some(50),
            ..RunListParams::default()
        })?;
        let later = |r: &captain_core::Run| {
            r.role == RunRole::Worker && r.trial_id.is_none() && ms_from_iso(&r.created_at) > at
        };
        if runs.items.iter().any(later) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn told(said: &TaskReply, worked_since: bool) -> String {
    let id = &said.task_id;
    let quoted = |text: &str| format!("> {}", text.trim().replace('\n', "\n> "));
    if worked_since {
        let words = quoted(utf16_prefix(&said.text, MOST_CHARS));
        return format!(
            "\nThe task's page still shows the result as it was written before this last work:\n{words}\nUnless it still says all that they would want to know, write it anew now, for the whole task as it is: `capi task retell {id} --text '<words>'`, one or two sentences with what works, then at most four short lines in a list. One with what only the person can do or look at begins with {LEFT}; leave out what they did or settled since, and everything about PRs."
        );
    }
    let left: Vec<&str> = said.text.lines().filter(|l| l.contains(LEFT)).collect();
    if left.is_empty() {
        return String::new();
    }
    format!(
        "\nIts page shows this as left to the person:\n{}\nOnce they say that they did or settled one, write the result there anew without it: `capi task retell {id} --text '<words>'` (`capi task result {id}` has the words as they are).",
        quoted(&left.join("\n"))
    )
}

impl Captain {
    /// For the news that a task is done: what its page says that is not true any more, or will not be
    /// once the person has answered.
    pub(super) async fn page_words(&self, task_id: &str) -> String {
        let Some(report) = self.done_news.report().map(Arc::clone) else {
            return String::new();
        };
        let (store, id) = (Arc::clone(&self.store), task_id.to_owned());
        // A session's log can be long to read.
        let found = tokio::task::spawn_blocking(move || {
            let task = store.query(|c| c.task_row(&id))?;
            let Some(said) = report.own_reply(&task)? else {
                return Ok::<_, CaptainError>(String::new());
            };
            let since = store.query(|c| worked_since(c, &id, &said.at))?;
            Ok(told(&said, since))
        });
        match found.await {
            Ok(Ok(text)) => text,
            Ok(Err(e)) => {
                tracing::warn!(task = task_id, error = %e, "the words on a task's page not read");
                String::new()
            }
            Err(_) => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testkit::{Harness, create, live_run};

    fn said(text: &str) -> TaskReply {
        TaskReply {
            task_id: "t_1".into(),
            run_id: "r_1".into(),
            role: RunRole::Leader,
            model: "opus".into(),
            text: text.into(),
            text_cut: None,
            at: "2027-01-01T04:41:00.000Z".into(),
        }
    }

    #[test]
    fn words_older_than_the_work_are_to_be_written_anew() {
        let words = said("It prints.\n\n- 🙋 Print one.");
        let text = told(&words, true);
        assert!(
            text.contains("> It prints.\n> \n> - 🙋 Print one.\n"),
            "{text}"
        );
        assert!(text.contains("write it anew now") && text.contains("capi task retell t_1"));
    }

    #[test]
    fn what_is_left_to_the_person_is_named_with_the_way_to_take_it_off() {
        let text = told(&said("It prints.\n\n- 🙋 Print one.\n- No phone."), false);
        assert!(text.contains("> - 🙋 Print one.\nOnce they say"), "{text}");
        assert_eq!(told(&said("It prints."), false), "");
    }

    #[tokio::test]
    async fn a_worker_that_began_later_makes_the_words_old() {
        let h = Harness::new(true).await;
        let top = create(&h.store, json!({"title": "top"})).id;
        let part = create(&h.store, json!({"title": "part", "parentId": top})).id;
        let since = |at: &str| h.store.query(|c| worked_since(c, &top, at)).unwrap();
        assert!(!since("2020-01-01T00:00:00.000Z"));
        live_run(&h.store, Some(&part), RunRole::Worker);
        assert!(since("2020-01-01T00:00:00.000Z"));
        assert!(!since("2099-01-01T00:00:00.000Z"));
    }
}

//! Captain opened a new top-level task for work that continued a tree it already had (Luke 12/23).
//! Its instructions say to look first; this makes it look: the first `task.create` of a top-level
//! task is refused with the trees in the same place, and the same command again goes through. Once
//! in half an hour is enough, but for a tree that the person's words or the new task name
//! (`named_tree.rs`): that is asked about each time.
//! Only Captain: the person's own tasks go where they put them, leaders cannot make trees.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, PoisonError};

use captain_core::{DisplayState, TaskCreateParams, TaskNode, TaskVerify};
use captain_protocol::{CaptainError, ErrorCode, Role};

use super::Tasks;
use super::named_tree::{TITLE_NAMED, Words, pr_note, prs_of_trees, root_of};
use crate::clock::ms_from_iso;
use crate::domain::Call;
use crate::domains::captain::digest::{goal_line, recently_finished};
use crate::run_control::short_id;

/// Trees in one refusal, the last changed first.
const MAX_TREES: usize = 10;
/// Subtask titles per tree.
const MAX_KIDS: usize = 8;
/// A command repeated later than this is asked about again: other trees may be there by then.
const ASKED_MS: i64 = 30 * 60_000;

/// Small tasks of one message are made one after the other. Asked for each, six of them were twelve
/// commands.
const NEXT_MS: i64 = 2 * 60_000;

/// Titles of top-level tasks Captain was shown the trees for, and when; the last small task; and
/// where it was shown them, and when.
#[derive(Debug, Default)]
pub(super) struct Asked(
    Mutex<HashMap<String, i64>>,
    AtomicI64,
    Mutex<HashMap<String, i64>>,
);

impl Asked {
    /// Whether this title was asked about just now. That uses it up: the next task of that name is
    /// new work again.
    fn take(&self, title: &str, now: i64) -> bool {
        let mut m = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        m.retain(|_, at| now - *at < ASKED_MS);
        m.remove(title).is_some()
    }

    /// Whether `p` is one more small task beside one that just went through.
    fn is_next(&self, p: &TaskCreateParams, now: i64) -> bool {
        p.verify == Some(TaskVerify::Tests) && now - self.1.load(Ordering::Relaxed) < NEXT_MS
    }

    fn went_through(&self, p: &TaskCreateParams, now: i64) {
        if p.verify == Some(TaskVerify::Tests) {
            self.1.store(now, Ordering::Relaxed);
        }
    }

    /// Whether the trees of `place` were shown lately. Captain has read them then, and made those that
    /// came since itself: asked anew for each task, it sent the same command again ten times of ten,
    /// 4 to 10 s each, while the person waited (real Claude, 12/29).
    fn knows(&self, place: &Place, now: i64) -> bool {
        let m = self.2.lock().unwrap_or_else(PoisonError::into_inner);
        let at = place.key().and_then(|k| m.get(k));
        at.is_some_and(|at| now - at < ASKED_MS)
    }

    /// The same title again goes through.
    fn answered(&self, title: &str, now: i64) {
        let mut m = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        m.insert(title.to_owned(), now);
    }

    fn put(&self, title: &str, place: &Place, now: i64) {
        self.answered(title, now);
        if let Some(key) = place.key() {
            let mut m = self.2.lock().unwrap_or_else(PoisonError::into_inner);
            m.insert(key.to_owned(), now);
        }
    }
}

/// Where a tree's work happens. `Unknown`: no repository settled yet, so it may be any of them.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    NoRepo,
    Repo(String),
    Unknown,
}

impl Place {
    /// None: it may be any place, so nothing is known of it.
    fn key(&self) -> Option<&str> {
        match self {
            Self::NoRepo => Some(""),
            Self::Repo(top) => Some(top),
            Self::Unknown => None,
        }
    }

    fn may_be(&self, other: &Self) -> bool {
        self == other || *self == Self::Unknown || *other == Self::Unknown
    }
}

/// The PRs of each tree, by its top-level task.
type Prs = HashMap<String, Vec<String>>;

/// One tree as the refusal shows it.
fn row(n: &TaskNode, nodes: &HashMap<String, TaskNode>, prs: &Prs) -> String {
    let mut out = format!(
        "\n- {} \"{}\" ({}{})",
        short_id(&n.task.id),
        n.task.title,
        n.display_state,
        pr_note(prs.get(&n.task.id))
    );
    if let Some(goal) = goal_line(&n.task.brief) {
        let _ = write!(out, ": {goal}");
    }
    let mut kids: Vec<&TaskNode> = nodes
        .values()
        .filter(|k| {
            k.task.parent_id.as_deref() == Some(n.task.id.as_str()) && k.task.archived_at.is_none()
        })
        .collect();
    kids.sort_by(|a, b| a.task.ord.total_cmp(&b.task.ord));
    if !kids.is_empty() {
        let titles: Vec<&str> = kids
            .iter()
            .take(MAX_KIDS)
            .map(|k| k.task.title.as_str())
            .collect();
        let more = match kids.len().saturating_sub(MAX_KIDS) {
            0 => String::new(),
            m => format!(" and {m} more"),
        };
        let _ = write!(out, " Subtasks: {}{more}.", titles.join("; "));
    }
    out
}

fn refusal(
    title: &str,
    trees: &[&TaskNode],
    nodes: &HashMap<String, TaskNode>,
    prs: &Prs,
) -> CaptainError {
    let rows: String = trees
        .iter()
        .take(MAX_TREES)
        .map(|n| row(n, nodes, prs))
        .collect();
    CaptainError::new(
        ErrorCode::Validation,
        format!(
            "not created yet: \"{title}\" would be a new tree. Does it belong to one of these, in the same place?{rows}"
        ),
    )
    .with_hint(
        "it belongs when it fixes, completes or continues what that tree is for: then add it there, the way your task-sizing skill says for that tree's state (a finished tree too). The same repository alone is no reason. If it is separate work, run the same command again: it goes through",
    )
}

/// The `trees` that `words` name, each with what names it.
fn named<'a>(
    words: &Words,
    trees: &[&'a TaskNode],
    nodes: &HashMap<String, TaskNode>,
    prs: &Prs,
) -> Vec<(&'a TaskNode, String)> {
    let mut ids: HashMap<&str, Vec<&str>> = HashMap::new();
    for id in nodes.keys() {
        if let Some(root) = root_of(nodes, id) {
            ids.entry(root).or_default().push(id);
        }
    }
    let of = |n: &TaskNode| {
        let ids = ids.get(n.task.id.as_str()).map_or(&[][..], Vec::as_slice);
        words.name(n, ids, prs.get(&n.task.id).map_or(&[][..], Vec::as_slice))
    };
    let mut out: Vec<_> = trees.iter().filter_map(|n| Some((*n, of(n)?))).collect();
    // A title may be there by chance, the rest hardly.
    out.sort_by_key(|(_, why)| why == TITLE_NAMED);
    out
}

/// The refusal where words name trees: `why` is what names each.
fn named_refusal(
    title: &str,
    named: &[(&TaskNode, String)],
    nodes: &HashMap<String, TaskNode>,
    prs: &Prs,
) -> CaptainError {
    let mut rows = String::new();
    for (n, why) in named.iter().take(MAX_TREES) {
        let _ = write!(rows, "{} (named: {why})", row(n, nodes, prs));
    }
    let id = named.first().map_or("<id>", |(n, _)| n.task.id.as_str());
    CaptainError::new(
        ErrorCode::Validation,
        format!(
            "not created yet: \"{title}\" would be a new tree, but the person's words or this task name one that is there:{rows}"
        ),
    )
    .with_hint(format!(
        "a change to what it made, a review, a walkthrough or a document about it, an answer to a comment on its PR: all go under it, also when it is finished: `capi task new '<title>' --parent {id} --phase approved …`, or the way your task-sizing skill says for its state. Only when this is another matter that they spoke of beside it, or is to wait until its PR is merged, run the same command again: it goes through",
    ))
}

impl Tasks {
    async fn place(&self, repo: Option<&str>, no_repo: bool) -> Place {
        if no_repo {
            return Place::NoRepo;
        }
        match self.worktrees.resolve_repo(repo).await {
            Ok(top) => Place::Repo(top),
            Err(_) => Place::Unknown,
        }
    }

    /// Refuses Captain's new top-level task once when there are trees it may belong to.
    pub(super) async fn ask_which_tree(
        &self,
        p: &TaskCreateParams,
        call: &Call,
    ) -> Result<(), CaptainError> {
        if call.caller.kind != Role::Captain || p.parent_id.is_some() || call.opts.dry_run {
            return Ok(());
        }
        let now = self.rt.clock.now_ms();
        if self.asked.take(&p.title, now) {
            self.asked.went_through(p, now);
            return Ok(());
        }
        let nodes = self.store.query(captain_core::Core::task_nodes)?;
        let mut open: Vec<&TaskNode> = nodes
            .values()
            .filter(|n| n.task.parent_id.is_none())
            .filter(|n| match n.display_state {
                DisplayState::Cancelled | DisplayState::Archived => false,
                DisplayState::Done => recently_finished(n, now),
                _ => true,
            })
            .collect();
        open.sort_by_key(|n| std::cmp::Reverse(ms_from_iso(&n.task.updated_at)));
        let here = self.place(p.repo.as_deref(), p.no_repo == Some(true)).await;
        let mut trees = Vec::new();
        // One look per repository, however many trees it has.
        let mut seen: Vec<((Option<&str>, bool), Place)> = Vec::new();
        for n in open {
            let key = (n.task.repo.as_deref(), n.task.no_repo);
            let known = seen
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, at)| at.clone());
            let there = if let Some(at) = known {
                at
            } else {
                let at = self.place(key.0, key.1).await;
                seen.push((key, at.clone()));
                at
            };
            if here.may_be(&there) {
                trees.push(n);
            }
        }
        let made = self.made_by_tasks(p, now).await?;
        let (named, prs) = self.store.query(|c| {
            let mut prs = prs_of_trees(c, &nodes)?;
            for (url, id) in &made {
                if let Some(root) = root_of(&nodes, id) {
                    let its = prs.entry(root.to_owned()).or_default();
                    if !its.contains(url) {
                        its.push(url.clone());
                    }
                }
            }
            Ok((named(&Words::of(c, p, now)?, &trees, &nodes, &prs), prs))
        })?;
        if !named.is_empty() {
            self.asked.answered(&p.title, now);
            return Err(named_refusal(&p.title, &named, &nodes, &prs));
        }
        if self.asked.is_next(p, now) {
            self.asked.went_through(p, now);
            return Ok(());
        }
        // A second one of the same name is asked about all the same.
        let twin = trees.iter().any(|n| n.task.title == p.title);
        if trees.is_empty() || (!twin && self.asked.knows(&here, now)) {
            self.asked.went_through(p, now);
            return Ok(());
        }
        self.asked.put(&p.title, &here, now);
        Err(refusal(&p.title, &trees, &nodes, &prs))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::testkit::{Harness, init_repo, set_intent};
    use captain_core::{RunRole, TaskIntent};

    async fn captain(h: &Harness, p: Value) -> Result<Value, captain_protocol::ErrorBody> {
        let c = h.agent(RunRole::Captain, None);
        h.call_as(&c, "task.create", p, crate::domain::CallOptions::default())
            .await
    }

    async fn tree(h: &Harness, p: Value) -> String {
        h.ok("task.create", p).await["task"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// The person's message in the chat.
    fn says(h: &Harness, body: &str) {
        let quoll = h.agent(RunRole::Captain, None);
        let p = captain_core::AddMessageParams {
            run_id: quoll.run.as_ref().unwrap().id.clone(),
            turn_id: "turn".into(),
            kind: captain_core::CaptainMessageKind::UserText,
            body: body.to_owned(),
            origin: captain_core::Origin::User,
            ok: None,
        };
        h.store
            .command_as("user", |c, ctx| c.captain_add_message(ctx, &p))
            .unwrap();
    }

    /// Luke, 12/31: a walkthrough of a finished task's PR became a task of its own.
    #[tokio::test]
    async fn a_tree_that_the_words_name_is_asked_about_each_time() {
        let h = Harness::new(true).await;
        let done = tree(&h, json!({"title": "Export notes", "brief": "For ABC-12."})).await;
        let pr = "https://github.com/acme/notes/pull/41";
        h.ok(
            "artifact.add",
            json!({"taskId": done, "kind": "pr", "ref": pr}),
        )
        .await;
        set_intent(&h.store, &done, TaskIntent::Done);
        tree(&h, json!({"title": "Search notes"})).await;
        // The trees were shown just now, and a small task just went through.
        let small = |title: &str| json!({"title": title, "verify": "tests"});
        captain(&h, small("Colour")).await.unwrap_err();
        captain(&h, small("Colour")).await.unwrap();
        for (n, (said, why)) in [
            ("#41 帮我做个 PR walkthrough", "its PR #41"),
            ("review 一下 41，给我讲讲", "its PR #41"),
            (
                "Rosa left a comment on https://github.com/acme/notes/pull/41",
                "its PR #41",
            ),
            (
                &format!("[导出](captain://task/{done}) 再写份说明"),
                "its task t_",
            ),
            ("export notes 那个再写份说明", "its title"),
            ("ABC-12 还差一份说明", "its ticket ABC-12"),
        ]
        .into_iter()
        .enumerate()
        {
            says(&h, said);
            let p = small(&format!("Look {n}"));
            let e = captain(&h, p.clone()).await.unwrap_err();
            assert!(e.message.contains(why), "{said}: {}", e.message);
            assert!(!e.message.contains("Search notes"), "{}", e.message);
            let hint = e.hint.unwrap();
            assert!(
                hint.contains(&format!("--parent {done}")),
                "{said}: {}\n{hint}",
                e.message
            );
            // It is another matter after all.
            captain(&h, p).await.unwrap();
        }
        says(&h, "再加 41 个测试用例，还有深色模式");
        captain(&h, small("Dark mode")).await.unwrap();
        says(&h, "再看一眼");
        let brief = json!({"title": "Look", "brief": "Read PR #41 and explain it."});
        assert!(captain(&h, brief).await.is_err());
    }

    #[tokio::test]
    async fn a_task_of_the_same_message_is_not_named_by_it() {
        let h = Harness::new(true).await;
        let small = |title: &str| json!({"title": title, "verify": "tests"});
        says(&h, "do these: backup, and make it less slow");
        h.rt.clock.advance(5_000);
        captain(&h, small("Backup")).await.unwrap();
        captain(&h, small("Slow")).await.unwrap();
        // Said again later, it is the one they mean.
        h.rt.clock.advance(5_000);
        says(&h, "a walkthrough of the backup");
        assert!(captain(&h, small("Walkthrough")).await.is_err());
    }

    #[tokio::test]
    async fn small_tasks_of_one_message_are_not_asked_about() {
        let h = Harness::new(true).await;
        let small = |title: &str| json!({"title": title, "verify": "tests"});
        captain(&h, small("Slug")).await.unwrap();
        captain(&h, small("Date")).await.unwrap();
        captain(&h, small("Colour")).await.unwrap();
        // One of another kind is asked about.
        assert!(captain(&h, json!({"title": "Shop"})).await.is_err());
    }

    #[tokio::test]
    async fn a_small_task_some_minutes_later_is_asked_about() {
        let h = Harness::new(true).await;
        let small = |title: &str| json!({"title": title, "verify": "tests"});
        captain(&h, small("Slug")).await.unwrap();
        h.rt.clock.advance(NEXT_MS);
        assert!(captain(&h, small("Later")).await.is_err());
    }

    #[tokio::test]
    async fn the_trees_of_a_place_are_shown_once_in_a_while() {
        let h = Harness::new(true).await;
        tree(&h, json!({"title": "Export notes"})).await;
        tree(&h, json!({"title": "Research", "noRepo": true})).await;
        assert!(captain(&h, json!({"title": "Shop"})).await.is_err());
        captain(&h, json!({"title": "Shop"})).await.unwrap();
        captain(&h, json!({"title": "Cart"})).await.unwrap();
        // Another place, and a second task of the same name.
        let more = json!({"title": "More research", "noRepo": true});
        assert!(captain(&h, more).await.is_err());
        assert!(captain(&h, json!({"title": "Cart"})).await.is_err());
        h.rt.clock.advance(ASKED_MS);
        assert!(captain(&h, json!({"title": "Basket"})).await.is_err());
    }

    #[tokio::test]
    async fn captain_is_shown_the_trees_once_then_may_go_on() {
        let h = Harness::new(true).await;
        // Nothing to compare with.
        captain(&h, json!({"title": "First"})).await.unwrap();
        let root = tree(
            &h,
            json!({"title": "Export notes", "brief": "Write CSV files."}),
        )
        .await;
        tree(&h, json!({"title": "Quote commas", "parentId": root})).await;
        let e = captain(&h, json!({"title": "Export header"}))
            .await
            .unwrap_err();
        for part in [
            "Export notes",
            "Write CSV files.",
            "Subtasks: Quote commas.",
        ] {
            assert!(e.message.contains(part), "{e:?}");
        }
        assert!(e.hint.unwrap().contains("run the same command again"));
        // Under a tree: no question.
        captain(&h, json!({"title": "Export header", "parentId": root}))
            .await
            .unwrap();
        // The same command again is Captain's answer, good for one task.
        captain(&h, json!({"title": "Export header"}))
            .await
            .unwrap();
        assert!(
            captain(&h, json!({"title": "Export header"}))
                .await
                .is_err()
        );
        // Nobody asks the person.
        tree(&h, json!({"title": "By hand"})).await;
    }

    #[tokio::test]
    async fn an_answer_does_not_last() {
        let h = Harness::new(true).await;
        tree(&h, json!({"title": "Export notes"})).await;
        assert!(captain(&h, json!({"title": "New"})).await.is_err());
        h.rt.clock.advance(ASKED_MS);
        assert!(captain(&h, json!({"title": "New"})).await.is_err());
    }

    #[tokio::test]
    async fn finished_trees_count_archived_cancelled_and_other_places_do_not() {
        let h = Harness::new(true).await;
        init_repo(&h.ws.join("other"));
        let done = tree(&h, json!({"title": "Shipped"})).await;
        set_intent(&h.store, &done, TaskIntent::Done);
        let gone = tree(&h, json!({"title": "Dropped"})).await;
        set_intent(&h.store, &gone, TaskIntent::Cancelled);
        let old = tree(&h, json!({"title": "Shelved"})).await;
        h.ok("task.archive", json!({"id": old})).await;
        tree(&h, json!({"title": "Elsewhere", "repo": "other"})).await;
        tree(&h, json!({"title": "Research", "noRepo": true})).await;
        let e = captain(&h, json!({"title": "Follow-up"}))
            .await
            .unwrap_err();
        assert!(e.message.contains("Shipped"), "{e:?}");
        for not in ["Dropped", "Shelved", "Elsewhere", "Research"] {
            assert!(!e.message.contains(not), "{e:?}");
        }
        let e = captain(&h, json!({"title": "More research", "noRepo": true}))
            .await
            .unwrap_err();
        assert!(e.message.contains("Research") && !e.message.contains("Shipped"));
    }
}

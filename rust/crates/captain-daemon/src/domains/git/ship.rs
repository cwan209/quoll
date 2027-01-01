//! A finished tree goes out as a pull request (§19.3, #105; Luke 12/17: "open it automatically").
//! When a top-level task becomes done and its newest verdict is a pass, the daemon pushes the tree's
//! integration branch `captain/<root>` to `origin` and opens a draft PR from it to the default
//! branch, with the person's own git and gh logins. A worker whose task calls for a PR asks for it
//! earlier with `task.openPr` (`ship/open_pr.rs`). Anything that fails becomes an ask.
//! With no PR host (no origin, or one on this disk), the tree lands on the default branch instead
//! (`land.rs`, #347).

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use captain_core::domains::tasks::LogParams;
use captain_core::domains::tasks::in_another_repo;
use captain_core::{AskKind, AskListParams, AskState, CreateAskParams, Task, TaskIntent};
use captain_protocol::{AskReason, CaptainError, ErrorCode};

use super::cmd::git;
use super::integration::finished;
use super::land::{NOTHING_NOTE, has_no_origin, which_remote};
use super::worktrees::{Locks, Remote, Worktrees};
use crate::bus::Subscription;
use crate::config::DaemonConfig;
use crate::domain::{BoxFuture, Call, Domain, Registry};
use crate::domains::captain::service::push_second_look::PushRead;
use crate::domains::heard::Heard;
use crate::domains::subscriptions::service::Observed;
use crate::domains::verify::in_flight::InFlightFile;
use crate::domains::workspace_config::{self, PullRequestMode};
use crate::events::Committed;
use crate::run_control::short_id;
use crate::runtime::Runtime;
use crate::store::Store;
use opening::{NewPr, pr_url};
pub(crate) use undelivered::Undelivered;
use units::Base;
pub(crate) use unverified::UNVERIFIED_MARK;

pub(super) mod again;
mod arrived;
mod attach_pr;
mod below_first;
mod below_lands;
mod borrowed;
mod branch_gone;
mod cards;
mod cut_below;
mod elsewhere;
mod gh_read;
mod heard;
mod hook_refused;
mod in_turn;
mod kept_back;
mod landing;
pub mod late;
mod left_open;
mod left_standing;
mod lfs;
mod locked_out;
pub mod mend_card;
mod missed;
mod moved_out;
mod named_branch;
mod news;
#[cfg(test)]
mod no_default_tests;
mod no_room;
mod offline;
mod open_pr;
mod opening;
pub mod other_branch;
mod other_captain;
pub mod outgrown;
#[cfg(test)]
mod own_repo_tests;
#[cfg(test)]
mod own_work_tests;
mod pr_answers;
pub mod pr_buttons;
mod pr_checked;
mod pr_question;
pub(in crate::domains) mod pr_refresh;
pub(in crate::domains) mod pr_rule;
mod pr_text;
#[cfg(test)]
mod pr_text_tests;
pub mod push_to_pr;
mod quiet;
pub mod recheck;
mod refused;
mod restored;
mod retry;
mod reverted;
mod rewritten;
mod send_out;
mod sent_by_hand;
mod skipped_hook;
mod squashed;
mod stack;
mod submodules;
mod theirs;
mod unanswered;
mod undelivered;
mod unfinished;
mod units;
mod unverified;
mod went_into;

pub(in crate::domains::git) use lfs::is_lfs_hook;
pub(crate) use no_room::is_no_room;
pub(crate) use offline::{PAUSES, is_offline, waits_for_network};

pub struct ShipTrees {
    rt: Arc<Runtime>,
    store: Arc<Store>,
    worktrees: Arc<Worktrees>,
    in_flight: Mutex<HashSet<String>>,
    turns: in_turn::Turns,
    push_read: PushRead,
    wish_read: push_to_pr::WishRead,
    /// PRs that conflicted while their task was open (`outgrown.rs`).
    conflicts: InFlightFile<Observed>,
    /// Finished tasks to check once more (`recheck.rs`).
    rechecks: InFlightFile<recheck::Due>,
    /// One landing at a time per repository (`landing.rs`).
    landing: Locks,
    /// Tasks being pushed, opened as a PR or landed, for the next daemon to finish
    /// (`unfinished.rs`).
    saved: InFlightFile,
    heard: Heard,
    /// News of PRs nobody has dealt with yet (`news.rs`).
    news: InFlightFile<serde_json::Value>,
    /// Answers on cards about PRs, by the card, that were not acted on yet (`pr_answers.rs`).
    answers: InFlightFile<String>,
    waits: offline::Waits,
    sub: Mutex<Option<Subscription>>,
    broke_sub: Mutex<Option<Subscription>>,
    polled_sub: Mutex<Option<Subscription>>,
    /// When PRs were merged last (`quiet.rs`).
    merges: quiet::Merges,
    /// Trouble that open PRs are in (`left_standing.rs`).
    standing: Mutex<left_standing::Standing>,
}

impl std::fmt::Debug for ShipTrees {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShipTrees").finish_non_exhaustive()
    }
}

/// Whether a passed tree's PR opens by itself, and how: `CAPTAIN_AUTO_PR` (off in test mode unless
/// =1), then config.json `git.pullRequest`.
#[must_use]
pub fn auto_pr(config: &DaemonConfig) -> PullRequestMode {
    if !config.flag("CAPTAIN_AUTO_PR") {
        return PullRequestMode::Off;
    }
    workspace_config::load(&config.home)
        .git
        .pull_request
        .unwrap_or_default()
}

impl ShipTrees {
    #[must_use]
    pub fn new(rt: Arc<Runtime>, store: Arc<Store>, worktrees: Arc<Worktrees>) -> Arc<Self> {
        let saved = InFlightFile::named(&rt.config.home, "landing-in-flight.json");
        let heard = Heard::named(&rt.config.home, "done-heard.json");
        let news = InFlightFile::named(&rt.config.home, "pr-news.json");
        let answers = InFlightFile::named(&rt.config.home, "pr-answers.json");
        let conflicts = InFlightFile::named(&rt.config.home, "pr-conflicts.json");
        let rechecks = InFlightFile::named(&rt.config.home, "rechecks.json");
        Arc::new(Self {
            rt,
            store,
            worktrees,
            in_flight: Mutex::default(),
            turns: in_turn::Turns::default(),
            push_read: PushRead::default(),
            wish_read: push_to_pr::WishRead::default(),
            conflicts,
            rechecks,
            landing: Mutex::default(),
            saved,
            heard,
            news,
            answers,
            waits: offline::Waits::default(),
            sub: Mutex::new(None),
            broke_sub: Mutex::new(None),
            polled_sub: Mutex::new(None),
            merges: quiet::Merges::default(),
            standing: Mutex::default(),
        })
    }

    /// What of a finished task has to go out, and how; `None` when nothing does.
    fn due(&self, root_id: &str) -> Result<Option<(Task, String, PullRequestMode)>, CaptainError> {
        let Some(found) = self.finished_tree(root_id)? else {
            return Ok(None);
        };
        let by_itself = self.passed(root_id)? && !self.left_its_tree(&found.0)?;
        let goes = by_itself || self.told_to_deliver(&found.0)?;
        Ok(goes.then_some(found))
    }

    /// A done task that goes out by itself, not inside its parent; verified or not.
    fn finished_tree(
        &self,
        root_id: &str,
    ) -> Result<Option<(Task, String, PullRequestMode)>, CaptainError> {
        let mut mode = auto_pr(&self.rt.config);
        let task = self.store.query(|c| c.task_get(root_id))?.task.task;
        let unit = self.worktrees.is_pr_unit(&task)?;
        // `off` stops the PR nobody asked for; a plan with one per subtask asked. Work in another
        // repository has one only because it can go nowhere else.
        let asked = match &task.parent_id {
            Some(above) if in_another_repo(&task) => {
                self.store.query(|c| c.task_row(above))?.pr_per_subtask == Some(true)
            }
            _ => unit,
        };
        if asked && mode == PullRequestMode::Off && self.rt.config.flag("CAPTAIN_AUTO_PR") {
            mode = PullRequestMode::Draft;
        }
        if mode == PullRequestMode::Off {
            return Ok(None);
        }
        if (task.parent_id.is_some() && !unit) || task.intent != TaskIntent::Done {
            return Ok(None);
        }
        let rec = self.store.query(|c| c.worktree_for_task(root_id))?;
        Ok(rec.map(|r| (task, r.repo, mode)))
    }

    pub async fn ship(&self, root_id: &str) -> Result<Option<String>, CaptainError> {
        let Some((task, repo, mode)) = self.finished_tree(root_id)? else {
            self.kept_back(root_id).await?;
            return Ok(None);
        };
        if !self.in_turn(&task, &repo).await? {
            return Ok(None);
        }
        // Before the first push: from here on the next daemon finishes what this one can't.
        self.begun(&task.id);
        let sign_in = self.waits.is_for_sign_in(&task.id);
        self.waits.begin(&task.id);
        let settings = workspace_config::load(&self.rt.config.home).usable("git");
        let out = match settings.and_then(|()| self.due(root_id)) {
            Ok(Some(_)) => self.send(&task, &repo, mode).await,
            Ok(None) => self.offer(&task, &repo).await.map(|()| None),
            Err(e) => Err(e),
        };
        let mut asked = true;
        if out.is_ok()
            && let Err(e) = self.unanswered(&task, &repo).await
        {
            // Its look at the PR takes up to 15 s. A stop in them left a reviewer without an answer
            // and the person without a word (exploratory, 12/30): the next daemon looks again.
            asked = !self.rt.shutdown.is_cancelled();
            tracing::error!(task = task.id, error = %e, "nobody hears that a PR stays in trouble");
        }
        // A failure nobody hears of would leave the task done and its work on its branch. When not
        // even the card can be written (the daemon is stopping), the next daemon tries again.
        let told = match &out {
            Ok(_) => asked,
            Err(e) => self.broke_off(&task, &repo, &e.body.message).await.is_ok(),
        };
        if !self.waits.is_waiting(&task.id) && told {
            if !self.has_next(&task.id) {
                self.saved.forget(&task.id);
            }
            if sign_in && out.is_ok() {
                self.waits.signed_in(std::time::Instant::now());
            }
            if let Err(e) = self.close_offline_cards(&task) {
                tracing::warn!(task = task.id, error = %e, "a card about the network stays open");
            }
        }
        self.in_flight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&task.id);
        out
    }

    async fn push(
        &self,
        task: &Task,
        repo: &str,
        mode: PullRequestMode,
    ) -> Result<Option<String>, CaptainError> {
        let repo_p = Path::new(repo);
        let branch = self.worktrees.branch_of(&task.id);
        let base = &self.worktrees.default_branch(repo_p).await;
        if !self.has_commits(repo_p, &branch, base).await? {
            if self.finish_landed(task, repo_p, &branch, base).await? {
                return Ok(None);
            }
            self.note(
                &task.id,
                format!("{NOTHING_NOTE}{branch} has no commits beyond {base}."),
            )?;
            return Ok(None);
        }
        if let Remote::Unclear(names) = self.worktrees.remote(repo_p).await? {
            self.ask(task, &which_remote(repo_p, &branch, base, &names))?;
            return Ok(None);
        }
        if has_no_origin(&self.worktrees, repo_p).await? {
            self.land_tree(task, repo_p, &branch, base).await?;
            return Ok(None);
        }
        let answer = if self.worktrees.local_origin_dir(repo_p).await.is_some() {
            unverified::MERGE
        } else {
            unverified::OPEN_PR
        };
        let tip = format!("refs/heads/{branch}");
        if self.late(task, repo_p, &tip, base, answer).await? {
            return Ok(None);
        }
        if !self.pushed(task, repo_p, &branch).await? {
            return Ok(None);
        }
        let base = Base {
            branch: base.to_owned(),
            ..Base::default()
        };
        self.open_pr(task, repo_p, &branch, &base, mode).await
    }

    async fn has_commits(
        &self,
        repo_p: &Path,
        branch: &str,
        base: &str,
    ) -> Result<bool, CaptainError> {
        let tip = format!("refs/heads/{branch}");
        let not_on = self.worktrees.not_on(repo_p, base).await;
        let mut args = vec!["rev-list", "--count", &tip];
        args.extend(not_on.iter().map(String::as_str));
        let ahead = Box::pin(git(repo_p, &args, &self.worktrees.git_options(repo_p))).await;
        if ahead.code != 0 {
            let why = ahead.stderr.trim();
            return Err(CaptainError::new(
                ErrorCode::Internal,
                format!("could not compare {branch} with {base}: {why}"),
            ));
        }
        Ok(ahead.stdout.trim() != "0")
    }

    fn note(&self, id: &str, text: String) -> Result<(), CaptainError> {
        // daemon.log too: the note alone left no trace of what shipping did (#266).
        tracing::info!(task = id, outcome = %text, "ship");
        let p = LogParams {
            id: id.to_owned(),
            kind: "note".into(),
            text,
        };
        self.store
            .command_as("system", |c, ctx| c.task_log(ctx, &p))?;
        Ok(())
    }

    /// The card first: of the two, it is the one a stop in between must not lose.
    fn ask(&self, task: &Task, text: &str) -> Result<(), CaptainError> {
        self.ask_offering(task, text, &[retry::RETRY])
    }

    fn ask_offering(&self, task: &Task, text: &str, options: &[&str]) -> Result<(), CaptainError> {
        self.card(task, text, options, AskReason::WorkNotDelivered)?;
        self.close_offers(task)
    }

    fn card(
        &self,
        task: &Task,
        text: &str,
        options: &[&str],
        reason: AskReason,
    ) -> Result<(), CaptainError> {
        let p = CreateAskParams {
            goes_on_with: None,
            reason: Some(reason),
            options: options.iter().map(|&o| o.to_owned()).collect(),
            kind: Some(AskKind::Event),
            route_to: Some("user".into()),
            task_id: Some(task.id.clone()),
            body: format!(
                "Task {} \"{}\"{}{text}",
                short_id(&task.id),
                task.title,
                self.mark(&task.id)?
            ),
            run_id: None,
            request_id: None,
        };
        // Its PR conflicts, is looked at again and still does: the person has that card already.
        let open = AskListParams {
            task_id: Some(task.id.clone()),
            state: Some(AskState::Open),
            ..AskListParams::default()
        };
        let open = self.store.query(|c| c.ask_all(&open))?;
        if open.iter().any(|a| a.text() == p.body) {
            return Ok(());
        }
        self.store
            .command_as("system", |c, ctx| c.ask_create(ctx, &p))?;
        self.note(&task.id, text.to_owned())
    }

    fn on_committed(self: &Arc<Self>, batch: &Committed) {
        self.hear_merges(batch);
        let done = finished(batch);
        let answers = retry::answered(batch);
        let news = news::news_in(&batch.0);
        let moved = moved_out::moved(batch);
        let back = restored::restored(batch);
        let more = !moved.is_empty() || !back.is_empty();
        if done.is_empty() && news.is_empty() && answers.is_empty() && !more {
            return;
        }
        let seq = batch.0.last().map_or(0, |e| e.seq);
        self.heard.begin(seq);
        let me = Arc::clone(self);
        tokio::spawn(async move {
            me.keep_news(&news);
            // All of them first: shipping one can take minutes, and the others wait for it.
            for id in &done {
                if me.has_to_go(id) {
                    me.begun(id);
                }
            }
            let again = me.to_retry(&answers);
            for id in &again {
                me.begun(id);
            }
            for ask in me.kept_answers(&answers) {
                tokio::spawn(Arc::clone(&me).do_as_told(ask));
            }
            // A stopping daemon can't read the answers: the next one looks for them.
            if answers.is_empty() || !me.rt.shutdown.is_cancelled() {
                me.heard.saved(seq);
            }
            for id in again {
                let me = Arc::clone(&me);
                tokio::spawn(async move { me.retry(&id).await });
            }
            me.act_on_news(news);
            for m in &moved {
                if let Err(e) = me.moved_out(m).await {
                    tracing::warn!(task = m, error = %e, "could not tell whether a moved task was delivered");
                }
            }
            for id in &back {
                if let Err(e) = me.restored(id).await {
                    tracing::error!(task = id, error = %e, "the card of a restored task is not back");
                }
            }
            for id in done {
                if let Err(e) = super::outputs::record(&me.store, &me.worktrees, &id) {
                    tracing::warn!(task = id, error = %e, "could not list what a task made");
                }
                if let Err(e) = me.ship(&id).await {
                    tracing::error!(task = id, error = %e, "shipping a finished tree failed");
                }
                if let Err(e) = me.arrived(&id).await {
                    tracing::error!(task = id, error = %e, "work that came after its tree was done stays unsaid");
                }
                if let Err(e) = me.kept_conflict(&id).await {
                    tracing::error!(task = id, error = %e, "nobody mends a finished task's PR");
                }
                me.look_how_it_lands(&id).await;
            }
        });
    }
}

impl Domain for ShipTrees {
    fn name(&self) -> &'static str {
        "ship"
    }

    fn register(self: Arc<Self>, reg: &mut Registry) -> Result<(), CaptainError> {
        let me = Arc::clone(&self);
        reg.method("task.openPr", move |p: open_pr::Params, call: Call| {
            let me = Arc::clone(&me);
            async move { me.open_when_asked(call.caller.kind, &p).await }
        })?;
        let me = Arc::clone(&self);
        reg.method("captain.openPr", move |p: named_branch::Params, _: Call| {
            let me = Arc::clone(&me);
            async move { me.open_from_named(&p).await }
        })?;
        let me = Arc::clone(&self);
        reg.method("captain.readyPr", move |p: send_out::Params, _: Call| {
            let me = Arc::clone(&me);
            async move { me.send_out(&p).await }
        })?;
        let me = Arc::clone(&self);
        reg.method("task.pushToPr", move |p: push_to_pr::Params, call: Call| {
            let me = Arc::clone(&me);
            async move { me.push_to_pr(call.caller.kind, &p).await }
        })?;
        let me = Arc::clone(&self);
        reg.method("task.attachPr", move |p: attach_pr::Params, call: Call| {
            let me = Arc::clone(&me);
            async move { me.attach_pr(&call, &p).await }
        })?;
        let me = Arc::clone(&self);
        reg.method("task.mergePr", move |p: pr_buttons::Merge, _: Call| {
            let me = Arc::clone(&me);
            async move { me.merge_for_person(&p).await }
        })?;
        let me = Arc::clone(&self);
        reg.method("task.readyPr", move |p: pr_buttons::Ready, _: Call| {
            let me = Arc::clone(&me);
            async move { me.ready_for_person(&p).await }
        })?;
        Ok(())
    }

    fn start(self: Arc<Self>) -> BoxFuture<'static, Result<(), CaptainError>> {
        // Before anything can add to them.
        self.conflicts.load();
        let me = Arc::clone(&self);
        let sub = self.rt.bus.on(move |c: &Committed| me.on_committed(c));
        *self.sub.lock().unwrap_or_else(PoisonError::into_inner) = Some(sub);
        self.watch_cards();
        self.watch_waiting();
        self.watch_rechecks();
        self.watch_left_standing();
        self.hear_broken();
        let mut pending: HashSet<String> = self.saved.load().into_keys().collect();
        let mut news = self.news.load();
        self.answers.load();
        match self.unheard() {
            Ok(u) => {
                pending.extend(u.done);
                news.extend(u.news);
            }
            Err(e) => tracing::warn!(error = %e, "could not look for what nobody heard of"),
        }
        tokio::spawn(Arc::clone(&self).finish_pr_answers());
        tokio::spawn(Arc::clone(&self).finish_news(news));
        // Read now: what finishes from here on is this daemon's own work.
        let done = self.finished_before(&pending);
        tokio::spawn(Arc::clone(&self).finish_shipping(pending, done));
        Box::pin(async { Ok(()) })
    }

    fn stop(self: Arc<Self>) -> BoxFuture<'static, ()> {
        for sub in [&self.sub, &self.polled_sub] {
            sub.lock().unwrap_or_else(PoisonError::into_inner).take();
        }
        Box::pin(async {})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_pr_urls() {
        assert_eq!(
            pr_url("Creating pull request\nhttps://github.com/a/b.c/pull/12\n").as_deref(),
            Some("https://github.com/a/b.c/pull/12")
        );
        assert!(pr_url("no").is_none());
    }

    #[tokio::test]
    async fn passed_tree_is_pushed_to_a_local_origin_without_an_ask() {
        use captain_core::RecordVerdictParams;
        use serde_json::json;

        use crate::domains::git::worktrees::WorktreeDeps;
        use crate::testkit::{commit_file, create, init_repo, set_intent, sh_git, store};

        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("ws");
        let ws_dir = ws.clone();
        init_repo(&ws);
        let origin = dir.path().join("origin.git");
        sh_git(
            dir.path(),
            &["init", "-q", "--bare", origin.to_str().unwrap()],
        );
        sh_git(&ws, &["remote", "add", "origin", origin.to_str().unwrap()]);
        let home = dir.path().join("home");
        let rt = crate::testkit::runtime_with(&home, &[("CAPTAIN_AUTO_PR", "1")]);
        let st = store(&rt);
        let wt = Worktrees::new(WorktreeDeps {
            store: Arc::clone(&st),
            workspace: ws,
            worktrees_dir: home.join("worktrees"),
            git_env: None,
            on_removed: None,
            integration: None,
        });
        let ship = ShipTrees::new(Arc::clone(&rt), Arc::clone(&st), Arc::clone(&wt));
        let root = create(&st, json!({"title": "root"}));
        let w = wt.ensure(&root.id).await.unwrap();
        commit_file(Path::new(&w.path), "f.txt", "x\n");
        assert_eq!(ship.ship(&root.id).await.unwrap(), None, "not done yet");
        set_intent(&st, &root.id, TaskIntent::Done);
        let v: RecordVerdictParams = serde_json::from_value(json!({
            "taskId": root.id, "runId": null, "verifierRunId": null, "stage": "verifier",
            "result": "pass", "summary": "ok"
        }))
        .unwrap();
        st.command_as("system", |c, ctx| c.verdict_record(ctx, &v))
            .unwrap();
        assert_eq!(ship.ship(&root.id).await.unwrap(), None);
        let pushed = sh_git(
            &origin,
            &[
                "rev-parse",
                &format!("refs/heads/{}", wt.branch_of(&root.id)),
            ],
        );
        assert_eq!(pushed.len(), 40);
        // #347: with no PR host the default branch moves too, so the next tree starts from it.
        assert_eq!(sh_git(&ws_dir, &["rev-parse", "main"]), pushed);
        assert_eq!(sh_git(&origin, &["rev-parse", "main"]), pushed);
        let asks = st
            .query(|c| c.ask_list(&captain_core::AskListParams::default()))
            .unwrap();
        assert!(asks.items.is_empty(), "{:?}", asks.items);
    }
}

//! Starts ready leaves (§13). Subtasks are dispatched, and a top-level task without subtasks once
//! its plan was approved (a one-step draft, ^b c then y y): approving said "run it". A top-level
//! task created approved is a card the person runs. A task is started at most once: one with any
//! earlier worker run (failed, or ended without being marked done) waits for a person or its
//! leader, so a failing task can't loop and a daemon restart can't start it twice. A person
//! reopening a finished task (done → todo) is that person asking for it again (#254).
//!
//! On unless `CAPTAIN_SCHEDULER=0` (off in test mode unless `=1`): off is manual mode.

pub mod after_merge;
mod away;
mod dead_wait;
pub mod finished;
pub(super) mod go_on;
pub mod handover_told;
mod installs;
pub mod leader_guide;
pub mod leader_questions;
pub mod leaderless;
mod leaders;
mod next_step;
mod not_joined;
mod order;
mod queue;
mod repo_back;
pub mod shadow;
mod split;
mod stalled;
mod still_failing;
pub mod stuck;
pub mod took;
mod unheard_worker;
mod unsplit;
pub mod watchdog;
pub mod worker_handover;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use captain_core::{RunRole, RunState, TaskNode};
use captain_protocol::CaptainError;
use futures_util::future::join_all;
use serde_json::Value;
use tokio::sync::mpsc;

pub use finished::FinishedTasks;
pub use leader_questions::LeaderQuestions;
pub use leaders::Leaders;
pub(in crate::domains) use next_step::{before_reopen, last_planner};
pub use took::Measured;
pub use watchdog::Watchdog;
pub use worker_handover::WorkerHandover;

use crate::bus::Subscription;
use crate::domain::{BoxFuture, Domain, Registry};
use crate::domains::git::worktrees::looking_once;
use crate::domains::lessons::giving;
use crate::domains::runs::service::overtaken;
use crate::events::Committed;
use crate::own_lock::{self, OwnGuard};
use crate::run_control::StartRunRequest;
use crate::runtime::Runtime;
use crate::store::Store;
use shadow::{Step, acting};
use stuck::{changed_at, clear_start_failure, raise_start_failure};

#[derive(Debug, Clone, Copy)]
pub struct SchedulerConfig {
    pub enabled: bool,
    /// Worker runs busy at once (not idle), counting ones people started by hand.
    pub max_workers: usize,
    /// Wait this long after the last task or run event before dispatching, so a tree built call
    /// by call (task new, task block, …) is complete before its first leaf starts.
    pub settle: Duration,
}

impl SchedulerConfig {
    #[must_use]
    pub fn from(cfg: &crate::config::DaemonConfig) -> Self {
        let test = cfg.test;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let max_workers = cfg.seconds("CAPTAIN_MAX_WORKERS", 5.0).max(1.0) as usize;
        let settle_ms = cfg.seconds(
            "CAPTAIN_SCHEDULER_SETTLE_MS",
            if test { 300.0 } else { 3000.0 },
        );
        Self {
            enabled: cfg.flag("CAPTAIN_SCHEDULER"),
            max_workers,
            settle: Duration::from_secs_f64(settle_ms / 1000.0),
        }
    }
}

#[derive(Debug, Default)]
struct State {
    /// Tasks that failed to start, and when they or those above them had last changed: retried once
    /// they change again.
    failed: HashMap<String, String>,
    /// Worker runs of split tasks already decided on (split.rs).
    split_seen: HashSet<String>,
    /// The first poke that no pass has followed yet.
    poked_at: Option<Instant>,
    /// Origin did not answer whether a merge brought its work: asked again then.
    ask_origin_at: Option<Instant>,
    subs: Vec<Subscription>,
    worker: Option<tokio::task::JoinHandle<()>>,
    /// No event says that time went by.
    timer: Option<tokio::task::JoinHandle<()>>,
    /// Nor that a repository is there again (`repo_back.rs`).
    repos: Option<tokio::task::JoinHandle<()>>,
}

#[derive(Debug)]
pub struct Scheduler {
    rt: Arc<Runtime>,
    store: Arc<Store>,
    leaders: Arc<Leaders>,
    /// Measures a split task's work (split.rs); none in tests that don't need it.
    worktrees: Option<Arc<crate::domains::git::worktrees::Worktrees>>,
    config: SchedulerConfig,
    /// Bumped by every poke: only the newest timer runs a pass.
    pokes: AtomicU64,
    /// The poke whose pass ran last.
    passed: AtomicU64,
    /// Passes never overlap: a poke during one runs another right after.
    passing: tokio::sync::Mutex<()>,
    state: Mutex<State>,
}

/// A pass is put off for this many settle delays at most. Put off by every event, it did not come for
/// 100 s while five agents worked: a new task just waited (real Claude, 12/29).
const PUT_OFF: u32 = 5;

/// Worker states that take a slot. An idle worker waits for input and costs nothing; a finished
/// worker sits idle until someone stops it, so counting idle ones would stall the queue for good.
fn busy(s: RunState) -> bool {
    matches!(
        s,
        RunState::Queued | RunState::Starting | RunState::Working | RunState::WaitingPermission
    )
}

impl Scheduler {
    #[must_use]
    pub fn new(
        rt: Arc<Runtime>,
        store: Arc<Store>,
        leaders: Arc<Leaders>,
        worktrees: Option<Arc<crate::domains::git::worktrees::Worktrees>>,
        config: SchedulerConfig,
    ) -> Arc<Self> {
        Arc::new(Self {
            rt,
            store,
            leaders,
            worktrees,
            config,
            pokes: AtomicU64::new(0),
            passed: AtomicU64::new(0),
            passing: tokio::sync::Mutex::new(()),
            state: Mutex::new(State::default()),
        })
    }

    fn lock(&self) -> OwnGuard<'_, State> {
        own_lock::lock(&self.state)
    }

    /// Schedule a pass after the settle delay; events inside it push it back, for a while.
    pub fn poke(self: &Arc<Self>) {
        let n = self.pokes.fetch_add(1, Ordering::Relaxed) + 1;
        self.lock().poked_at.get_or_insert_with(Instant::now);
        let me = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(me.config.settle).await;
            let newest = me.pokes.load(Ordering::Relaxed) == n;
            let due = me
                .lock()
                .poked_at
                .take_if(|at| newest || at.elapsed() >= me.config.settle * PUT_OFF)
                .is_some();
            if newest || due {
                me.passed.store(n, Ordering::Relaxed);
                me.turn().await;
            }
        });
    }

    /// A pass, and another one when something is over that no event tells of.
    async fn turn(self: &Arc<Self>) {
        self.pass().await;
        self.follow_installs();
        // No event says that a merge which brought no card is through.
        let joining = self.leaders.lock().joining.take();
        if let Some(id) = joining {
            self.rt.joining.over(&id).await;
            self.poke();
        }
        // Nor that the network is back.
        let ask_origin = self.lock().ask_origin_at.filter(|t| *t > Instant::now());
        if let Some(at) = ask_origin {
            tokio::time::sleep_until(at.into()).await;
            self.poke();
        }
        // No event says that a pause is over.
        let away = self.leaders.lock().away.next(Instant::now());
        let paused = self.rt.run_control().next_start();
        if let Some(at) = away.into_iter().chain(paused).min() {
            tokio::time::sleep_until(at.into()).await;
            self.poke();
        }
    }

    /// One dispatch pass.
    pub async fn pass(&self) {
        let _one = self.passing.lock().await;
        self.rt.run_control().release_starts();
        if let Err(err) = looking_once(Box::pin(self.leaders.pass())).await {
            tracing::error!(error = %err, "leader pass failed");
        }
        self.settle_splits().await;
        if let Err(err) = looking_once(Box::pin(self.settle_merges())).await {
            tracing::error!(error = %err, "could not look for merges tasks wait for");
        }
        let picked = match self.pick() {
            Ok(p) => p,
            Err(err) => {
                tracing::error!(error = %err, "scheduler could not pick tasks");
                return;
            }
        };
        looking_once(Box::pin(self.start_all(picked))).await;
    }

    async fn start_all(&self, picked: Vec<TaskNode>) {
        self.pick_lessons(&picked).await;
        for task in picked {
            // Starts take their turn, seconds each. What the person cancelled, paused or archived
            // since the pick, the task or one above it, starts no more (exploratory D23).
            match self.still_startable(&task) {
                Ok(true) if self.leaders.installs_first(&task.task.id, true).await => {}
                Ok(true) => self.dispatch(&task).await,
                Ok(false) => tracing::info!(task = task.task.id, "not started: no longer ready"),
                Err(err) => tracing::error!(error = %err, "scheduler could not check a task"),
            }
        }
    }

    /// A model takes seconds for each, so all are asked about at once, and before the last look at
    /// whether a task may still start.
    async fn pick_lessons(&self, tasks: &[TaskNode]) {
        let each = tasks
            .iter()
            .map(|t| giving::prepare(&self.rt, &self.store, &t.task.id, RunRole::Worker));
        for done in join_all(each).await {
            if let Err(err) = done {
                tracing::error!(error = %err, "scheduler could not pick a task's lessons");
            }
        }
    }

    /// The tasks a pass would start now, in order.
    pub fn pick(&self) -> Result<Vec<TaskNode>, CaptainError> {
        let rc = self.rt.run_control();
        if rc.start_waits(None) {
            return Ok(Vec::new());
        }
        let most = if rc.starts_one() { 1 } else { usize::MAX };
        let (mut ready, free) = self.store.query(|c| {
            let active = c.runs_active()?;
            let free = self.free_slots(&active);
            let ready = if free == 0 {
                Vec::new()
            } else {
                self.startable(c, &active)?
            };
            Ok::<_, CaptainError>((ready, free))
        })?;
        ready.retain(|n| {
            let id = &n.task.id;
            !rc.start_waits(Some(id)) && !self.waits_for_network(id) && !rc.is_preparing(id)
        });
        self.store.query(|c| order::sort(c, &mut ready))?;
        ready.truncate(free.min(most));
        Ok(ready)
    }

    async fn dispatch(&self, task: &TaskNode) {
        // Asked before the start: a change that comes during it calls for another one.
        let changed = self
            .store
            .query(|c| changed_at(c, &task.task.id))
            .unwrap_or_else(|_| task.task.updated_at.clone());
        let started = async {
            let (model, effort) = crate::domains::tasks::inherit::model_and_effort(
                &self.rt,
                &self.store,
                &task.task,
                RunRole::Worker,
            )
            .await?;
            let brief = giving::prepared(&self.rt, &self.store, &task.task.id, RunRole::Worker)?;
            let model = model.unwrap_or_else(|| self.rt.config.default_model.clone());
            let mut req = StartRunRequest::new(&task.task.id, RunRole::Worker, brief, model);
            req.effort = effort;
            // The person may have chosen them for the start that failed.
            let (failed, before) = self.store.query(|c| {
                Ok::<_, CaptainError>((
                    unsplit::failed_start(c, task)?,
                    before_reopen(c, &task.task.id, RunRole::Worker)?,
                ))
            })?;
            if let Some(run) = failed {
                req.model = run.model;
                req.effort = run.effort;
            }
            acting(&self.rt.bus, &task.task.id, Step::StartWorker, "scheduler");
            let rc = self.rt.run_control();
            match before {
                Some(prev) => rc.take_up_again(&prev.id, req).await,
                None => rc.start_run(req, "system").await,
            }
        }
        .await;
        match started {
            Ok(run) => {
                tracing::info!(task = task.task.id, run = run.id, "scheduler started a run");
                self.leaders.lock().away.over(&task.task.id);
                if let Err(err) = clear_start_failure(&self.store, &task.task.id) {
                    tracing::warn!(task = task.task.id, error = %err, "could not close a start failure");
                }
            }
            // Someone started, cancelled or paused it between the pick and now.
            Err(err) if overtaken(&err) => {
                tracing::info!(task = task.task.id, error = %err, "not started: overtaken");
            }
            Err(err)
                if self
                    .leaders
                    .lock()
                    .away
                    .again(&task.task.id, &err, Instant::now()) =>
            {
                tracing::warn!(task = task.task.id, error = %err, "not started: the network is away");
            }
            Err(err) => {
                // A task that can't start (bad model, git failure) must not block the rest of the
                // queue, nor be retried on every event: it waits for a person, until someone
                // changes it.
                self.lock().failed.insert(task.task.id.clone(), changed);
                tracing::error!(task = task.task.id, error = %err, "scheduler could not start a task");
                if let Err(ask_err) = raise_start_failure(
                    &self.store,
                    &task.task.id,
                    &task.task.title,
                    &task.task.updated_at,
                    "",
                    &err,
                ) {
                    tracing::error!(error = %ask_err, "scheduler could not raise an ask");
                }
            }
        }
    }
}

/// What an agent does at the moment and what it has used: with several at work, there is always one.
const NOT_FOR_A_PASS: [&str; 2] = ["run.activity_changed", "run.usage"];

/// Events a pass reacts to.
fn relevant(e: &crate::events::PublishedEvent) -> bool {
    // A closed card may be what held a start.
    e.entity == "task"
        || e.entity == "ask"
        // A merge may be what a task waits for.
        || e.entity == "source"
        || e.json
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| t.starts_with("run.") && !NOT_FOR_A_PASS.contains(&t))
}

impl Domain for Scheduler {
    fn name(&self) -> &'static str {
        "scheduler"
    }

    fn register(self: Arc<Self>, _reg: &mut Registry) -> Result<(), CaptainError> {
        Ok(())
    }

    fn start(self: Arc<Self>) -> BoxFuture<'static, Result<(), CaptainError>> {
        if self.config.enabled {
            // The listener runs under the store lock: it hands the batch to a worker that reads
            // the store once the lock is free, in order.
            let (tx, mut rx) = mpsc::unbounded_channel::<(Vec<Arc<Value>>, bool)>();
            let sub = self.rt.bus.on(move |b: &Committed| {
                let poke = b.0.iter().any(relevant);
                let events: Vec<Arc<Value>> = b.0.iter().map(|e| Arc::clone(&e.json)).collect();
                let _ = tx.send((events, poke));
            });
            let me = Arc::clone(&self);
            let worker = tokio::spawn(async move {
                while let Some((events, poke)) = rx.recv().await {
                    if let Err(err) = me.leaders.observe(&events) {
                        tracing::warn!(error = %err, "could not collect leader news");
                    }
                    if poke {
                        me.poke();
                    }
                }
            });
            let me = Arc::clone(&self);
            let timer = tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    match me.leaders.tell_far_over() {
                        Ok(true) => me.poke(),
                        Ok(false) => {}
                        Err(err) => {
                            tracing::warn!(error = %err, "could not compare work with its estimate");
                        }
                    }
                }
            });
            let repos = tokio::spawn(Arc::clone(&self).watch_repos());
            let mut st = self.lock();
            st.subs.push(sub);
            st.repos = Some(repos);
            st.timer = Some(timer);
            st.worker = Some(worker);
            drop(st);
            self.poke();
        }
        Box::pin(async { Ok(()) })
    }

    fn stop(self: Arc<Self>) -> BoxFuture<'static, ()> {
        let mut st = self.lock();
        st.subs.clear();
        for t in [st.worker.take(), st.timer.take(), st.repos.take()]
            .into_iter()
            .flatten()
        {
            t.abort();
        }
        drop(st);
        // A pending timer finds a newer poke count and does nothing.
        self.pokes.fetch_add(1, Ordering::Relaxed);
        Box::pin(async {})
    }
}

#[cfg(test)]
#[allow(clippy::many_single_char_names)]
mod tests;

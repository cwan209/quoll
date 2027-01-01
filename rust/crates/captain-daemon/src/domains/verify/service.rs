//! task.verify (§12, §13): the workspace's verify commands first, in the task's worktree; only if
//! they pass does a headless verifier agent judge the acceptance criteria and record a verdict.
//! PASS finishes the task (its worker is stopped by the finished-tasks job); anything else goes
//! back to the worker and to whoever answers for the task (its leader, else the person) as a
//! `verify_fail` ask.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use captain_adapters::{PermissionMode, RunPolicy};
use captain_core::domains::asks::DismissParams;
use captain_core::{AskKind, AskListParams, AskState, Task, Verdict, VerdictResult};
use captain_protocol::{CaptainError, ErrorCode};
use serde::{Deserialize, Serialize};

mod added;
mod agents_turn;
pub mod answers;
mod breaks;
mod brief;
mod by_tests;
mod by_worker;
mod came_back;
mod careful;
mod changed;
mod checks;
mod commands;
mod cut_off;
mod died;
mod elsewhere;
pub(crate) mod findings;
pub(crate) mod forewarned;
mod handed_early;
mod held;
pub(crate) mod judge;
mod leader;
mod leader_wrote;
mod left_out;
mod lessons;
mod light;
mod mended;
mod merged;
mod not_checked;
mod off_branch;
pub(crate) mod one_unseen;
mod only_answered;
mod only_merged;
mod own_server;
mod panel;
mod person;
mod ports;
mod progress;
mod proven;
mod record;
mod recovery;
mod red_before;
mod repo_back;
mod reworded;
mod rework;
mod room_again;
mod seen;
mod settings_fixed;
mod settle;
mod shell_only;
mod shown;
mod small;
pub(in crate::domains) mod taken;
pub(crate) mod told;
mod turn_over;
mod undeliverable;
mod unsaid;
mod whole;
mod withdraw;

pub(crate) use judge::has_no_verdict;
pub(crate) use reworded::reworded_since;

use super::in_flight::{InFlightFile, Saved};
use super::shell::{Jail, JailPaths, tmp_dirs};
use super::verifier_model;
use crate::bus::Subscription;
use crate::domain::{BoxFuture, Call, Domain, Registry};
use crate::domains::asks::Asks;
use crate::domains::git::Worktrees;
use crate::domains::git::ship::late::CheckAgain;
use crate::domains::git::ship::recheck::MergedIn;
use crate::domains::git::worktrees::{OwnWork, TaskPlace, Undo, put_places};
use crate::domains::runs::agent_setup::AgentConfig;
use crate::domains::tasks::input::check_models;
use crate::domains::tasks::role_models::chosen;
use crate::events::Committed;
use crate::own_lock::{self, OwnGuard};
use crate::run_control::RunChanged;
use crate::runtime::Runtime;
use crate::store::Store;
use breaks::Briefs;
use checks::Checks;
use died::{Died, Kept};
use proven::Proven;
use seen::Seen;

/// Failed verifier checks on one task before its next failure goes to the person, not the leader.
pub const MAX_FAILED_CHECKS: usize = 3;

/// A verifier reads, runs and judges; it never edits (§10.4, §13). No edit tools exist. Bash runs
/// in the sandbox without asking (it has to run the program to judge it), except a short list of
/// dangerous commands, and is never retried outside it. A panel that records nothing is retried
/// once. Its worktree stays writable (test runs write caches and builds); that it changed nothing
/// is checked by the daemon, not trusted: a verdict from a verifier whose worktree changed is void.
#[must_use]
pub fn verifier_policy() -> RunPolicy {
    RunPolicy {
        allowed_tools: Some(["Bash", "Read", "Grep", "Glob"].map(String::from).to_vec()),
        // Nothing asks: a person approving a verifier's commands one by one defeats it (Mac mini
        // round 2: 3 of 4 verifiers asked, each for a command with `$?`).
        permission_mode: Some(PermissionMode::DontAsk),
        no_user_mcp: Some(true),
        ..RunPolicy::default()
    }
}

/// `--verifiers haiku,sonnet` or repeated flags; else the one model asked for, else the default.
pub fn verifier_models(
    model: Option<&str>,
    verifiers: Option<&[String]>,
    fallback: &str,
) -> Result<Vec<String>, CaptainError> {
    let listed: Vec<String> = verifiers
        .unwrap_or_default()
        .iter()
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .collect();
    if !listed.is_empty() && model.is_some() {
        return Err(CaptainError::new(
            ErrorCode::Validation,
            "give either --model or --verifiers, not both",
        ));
    }
    Ok(if listed.is_empty() {
        vec![model.unwrap_or(fallback).to_owned()]
    } else {
        listed
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VerifyParams {
    pub id: String,
    pub model: Option<String>,
    pub verifiers: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordParams {
    pub result: VerdictResult,
    pub passed: Option<i64>,
    pub total: Option<i64>,
    pub summary: String,
    /// The subtask a tree's leader judges (1.33.0); a verifier judges its own task.
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyOut {
    pub verdict: Option<Verdict>,
    pub verifier_run_id: Option<String>,
    pub verifier_run_ids: Vec<String>,
}

impl VerifyOut {
    /// Nothing was checked.
    const fn none() -> Self {
        Self {
            verdict: None,
            verifier_run_id: None,
            verifier_run_ids: Vec::new(),
        }
    }
}

/// The verifiers of one verification and what each has said so far.
#[derive(Debug, Clone)]
struct Panel {
    /// Tells two panels of one task apart (a retry replaces the first).
    id: u64,
    runs: Vec<String>,
    verdicts: HashMap<String, Verdict>,
    /// Verifiers that ended their turn without a verdict.
    silent: HashSet<String>,
    /// What started them, to start them again once if they all go quiet.
    models: Vec<String>,
    brief: Briefs,
    /// The verifier that only makes things go wrong (breaks.rs).
    breaker: Option<String>,
    /// Of two halves the one that answered first: its verdict waits for the other's.
    first: Option<String>,
    /// The worktree's HEAD and status when they started: a verifier must leave it as it was.
    before: String,
    retried: bool,
    /// Its silent verifier was asked for its verdict (unsaid.rs), or cannot be.
    asked: bool,
    /// Tries after a pause so far (died.rs).
    pauses: usize,
    died: Died,
    /// One got nowhere and was stopped (progress.rs), with its last command.
    stood_still: Option<String>,
    /// When the check began: a person's words to the worker shortly before it (#392) mean the
    /// worker may still be acting on them.
    started: Instant,
    /// The event log's head when the check began: a worker turn after it means it worked meanwhile.
    seq: i64,
    /// The event log's head when the task was handed over: a status change after it withdraws the
    /// check (withdraw.rs). Earlier than `seq` by the verify commands, and kept by a retry.
    since: i64,
    /// The event log's head when `brief` was written: criteria or a brief changed after it are not
    /// what these verifiers judge (reworded.rs). A retry reuses the brief and keeps this.
    worded: i64,
    /// Still starting the rest of the panel. Starts wait on each other (the start gate), so a fast
    /// verifier can answer before its peer exists; judging then would count one verdict as the
    /// panel's.
    starting: bool,
    /// A leader judging a subtask (Luke 12/21) that has started a turn since: its next idle is the
    /// end of that turn, the one that should have recorded the verdict.
    busy: HashSet<String>,
}

impl Panel {
    fn answered(&self) -> bool {
        self.verdicts.len() + self.silent.len() >= self.runs.len()
    }
}

#[derive(Debug, Clone)]
enum Flight {
    /// The verify commands, for a handover at this event (see `Panel::since`).
    Commands(i64),
    Panel(Box<Panel>),
}

#[derive(Debug, Default)]
struct State {
    in_flight: HashMap<String, Flight>,
    /// When the person last spoke to each task's worker (#392).
    spoke: HashMap<String, rework::Spoke>,
    /// The event log's head when each leader was last told of a person's answer, by its run.
    told: HashMap<String, i64>,
    /// What each verifier does, by its run.
    doing: HashMap<String, progress::Doing>,
    /// Checks to try again once the computer has room, by task.
    room: HashMap<String, room_again::Waiting>,
    subs: Vec<Subscription>,
}

#[derive(Debug)]
pub struct Verify {
    rt: Arc<Runtime>,
    store: Arc<Store>,
    worktrees: Arc<Worktrees>,
    asks: Arc<Asks>,
    auto: bool,
    /// A tree's live, idle leader judges a finished subtask instead of a fresh verifier (opt-in).
    leader_judges: bool,
    timeout: Duration,
    model: String,
    next_panel: AtomicU64,
    state: Mutex<State>,
    trials: OnceLock<Arc<crate::domains::trials::Trials>>,
    saved: InFlightFile,
    checks: Checks,
    /// What the daemon saw pass, for the verifier's brief.
    proven: Arc<Proven>,
    red_before: red_before::RedBefore,
    /// Leaders told of a person's answer: the tasks to check again when their turn ends.
    after_turn_of: InFlightFile<Vec<String>>,
    /// Held while a verdict is acted on; stopping waits for it.
    acting: tokio::sync::RwLock<()>,
}

impl Verify {
    #[must_use]
    pub fn new(
        rt: Arc<Runtime>,
        store: Arc<Store>,
        worktrees: Arc<Worktrees>,
        asks: Arc<Asks>,
    ) -> Arc<Self> {
        let auto = rt.config.flag("CAPTAIN_AUTO_VERIFY");
        // Off unless set to 1: on 12/21 a leader judged a leaf for $0.17 against a fresh
        // verifier's $0.09-0.11, its context (77-119k) read again on every reply.
        let leader_judges = rt.config.var("CAPTAIN_LEADER_VERIFIES_LEAVES") == Some("1");
        let timeout = Duration::from_secs_f64(rt.config.seconds("CAPTAIN_VERIFY_TIMEOUT_S", 600.0));
        let model = verifier_model(&rt.config);
        let saved = InFlightFile::new(&rt.config.home);
        let after_turn_of = InFlightFile::named(&rt.config.home, "verify-after-turn.json");
        after_turn_of.load();
        let proven = Proven::new(Arc::clone(&rt), Arc::clone(&worktrees));
        Arc::new(Self {
            checks: Checks::new(&rt.config.home),
            rt,
            store,
            worktrees,
            asks,
            auto,
            leader_judges,
            timeout,
            model,
            next_panel: AtomicU64::new(1),
            state: Mutex::new(State::default()),
            trials: OnceLock::new(),
            saved,
            proven,
            red_before: red_before::RedBefore::default(),
            after_turn_of,
            acting: tokio::sync::RwLock::default(),
        })
    }

    fn lock(&self) -> OwnGuard<'_, State> {
        own_lock::lock(&self.state)
    }

    /// Verification starts on its own when an agent hands a task over (`CAPTAIN_AUTO_VERIFY`).
    #[must_use]
    pub const fn auto(&self) -> bool {
        self.auto
    }

    /// By a verifier, as somebody asked for.
    pub async fn verify(
        self: &Arc<Self>,
        id: &str,
        model: Option<&str>,
        verifiers: Option<&[String]>,
    ) -> Result<VerifyOut, CaptainError> {
        // One verifier is a choice of its model.
        let (model, verifiers) = match (model, verifiers) {
            (None, Some([one])) if !one.trim().is_empty() && !one.contains(',') => {
                (Some(one.as_str()), None)
            }
            both => both,
        };
        self.verify_since(id, model, verifiers, self.log_head(), true)
            .await
    }

    /// Verify a task as it was handed over at event `since`. Not `asked` for: its tests can be enough.
    async fn verify_since(
        self: &Arc<Self>,
        id: &str,
        model: Option<&str>,
        verifiers: Option<&[String]>,
        since: i64,
        asked: bool,
    ) -> Result<VerifyOut, CaptainError> {
        let task = self.store.query(|c| c.task_get(id))?.task.task;
        let found = self.rt.programs.known(&self.rt.config).await;
        let usual = chosen(&self.rt.config, found, captain_core::RunRole::Verifier);
        let nobodys = usual.is_none() && model.is_none();
        let usual = usual.map_or_else(|| self.own_choice(&task), Ok)?;
        let models = verifier_models(model, verifiers, &usual)?;
        // A check that starts over names the models of the one before, which may have been for a small
        // part only.
        let ours = nobodys && (models == [usual.as_str()] || models == [self.model.as_str()]);
        let models = if ours { vec![usual] } else { models };
        check_models(models.iter().map(String::as_str))?;
        {
            let mut st = self.lock();
            if st.in_flight.contains_key(&task.id) {
                drop(st);
                return Err(self.already_checking(&task.id));
            }
            st.in_flight
                .insert(task.id.clone(), Flight::Commands(since));
        }
        self.saved.set(
            &task.id,
            Saved {
                models: models.clone(),
                since: Some(since),
                asked,
                ..Saved::default()
            },
        );
        let out = self.verify_inner(&task, (models, ours), since, asked).await;
        if out.is_err() || out.as_ref().is_ok_and(|o| o.verdict.is_some()) {
            let mut st = self.lock();
            if matches!(st.in_flight.get(&task.id), Some(Flight::Commands(s)) if *s == since) {
                st.in_flight.remove(&task.id);
            }
            drop(st);
            self.over(&task.id, 0, out.is_err());
        }
        if out.is_ok() {
            self.close_not_checked(&task.id);
        }
        out
    }

    async fn jail(&self, cwd: &Path) -> Jail {
        worker_jail(&self.rt.config, &self.worktrees, cwd).await
    }

    async fn verify_inner(
        self: &Arc<Self>,
        task: &Task,
        (models, ours): (Vec<String>, bool),
        since: i64,
        asked: bool,
    ) -> Result<VerifyOut, CaptainError> {
        if self.rt.archiving.over(&task.id).await && self.archived(&task.id).await? {
            self.drop_archived(std::slice::from_ref(&task.id));
            return Ok(VerifyOut::none());
        }
        self.supersede_fail_asks(&task.id)?;
        let worker = self.worker_of(&task.id)?;
        let place = self.worktrees.place(&task.id).await?;
        if let Some(verdict) = self.undeliverable(task, worker.as_ref()).await? {
            return Ok(VerifyOut {
                verdict: Some(verdict),
                verifier_run_id: None,
                verifier_run_ids: Vec::new(),
            });
        }
        self.merge_finished_kids(&task.id, &place).await;
        if self.work_left_out(task).await? {
            self.lock().in_flight.remove(&task.id);
            self.saved.forget(&task.id);
            return Ok(VerifyOut::none());
        }
        if !asked && let Some(out) = self.only_answered(task, &place, since).await? {
            return Ok(out);
        }
        let (own, repo) = match &place {
            TaskPlace::Git { repo, .. } => (
                self.worktrees.own_work_of(&task.id).await?,
                Some(repo.clone()),
            ),
            TaskPlace::Plain { .. } => (None, None),
        };
        // A tree without a repository has no build or tests to run (§15.2): the verifier judges
        // alone. So it does where a light task changed no file.
        let untouched = self.light_and_untouched(task, own.as_ref(), &place).await?;
        let commands = self.checks_for(repo.as_deref().filter(|_| !untouched))?;
        let live = self.checks.begin(&task.id, &commands, &self.rt.clock);
        let results = self
            .run_commands(&task.id, Path::new(place.path()), &live, since)
            .await?;
        // Dropped while the commands ran: the task's status changed.
        self.drop_withdrawn(&task.id)?;
        if !self.in_commands(&task.id, since) {
            return Ok(VerifyOut::none());
        }
        let Some(results) = results else {
            self.lock().in_flight.remove(&task.id);
            self.saved.forget(&task.id);
            self.never_ended(&task.id).await?;
            return Ok(VerifyOut::none());
        };
        if !commands.is_empty()
            && let Some(verdict) = self
                .commands_ended(task, &commands, &results, worker.as_ref(), &live)
                .await?
        {
            return Ok(VerifyOut {
                verdict: Some(verdict),
                ..VerifyOut::none()
            });
        }
        let work = by_tests::Work {
            task,
            place: &place,
            own: own.as_ref(),
            commands: &commands,
            since,
        };
        if !asked && let Some(out) = self.passed_by_tests(&work).await? {
            return Ok(out);
        }
        // The commands can take minutes: the verifier judges the task as it reads now.
        let worded = self.log_head();
        let task = &self.store.query(|c| c.task_get(&task.id))?.task.task;
        let judge = self.leaf_judge(task)?;
        let alone = models.len() == 1 && judge.is_none();
        let part = match own.as_ref().filter(|_| alone) {
            Some(own) => self.only_part(task, own, place.path()).await?,
            None => None,
        };
        let work = (own.as_ref(), place.path(), part.as_ref());
        let (models, light) = self
            .for_this_much(task, work, models, ours && alone)
            .await?;
        let breaks = self.to_break(task, own.as_ref(), alone && !light, part.as_ref())?;
        let commands = (!untouched).then_some(commands.as_slice());
        let brief = self
            .briefs(
                task,
                (own.as_ref(), place.path()),
                commands,
                (breaks, part, light),
            )
            .await?;
        let runs = self
            .start_panel(&task.id, models, brief, Kept::first(since, worded), judge)
            .await?;
        live.keep(&self.rt.config.runs_dir, &runs);
        Ok(VerifyOut {
            verdict: None,
            verifier_run_id: runs.first().cloned(),
            verifier_run_ids: runs,
        })
    }

    /// What the verifiers are told of the work `own` in `path`.
    async fn briefs(
        &self,
        task: &Task,
        (own, path): (Option<&OwnWork>, &str),
        commands: Option<&[String]>,
        (breaks, part, light): (Option<String>, Option<added::Part>, bool),
    ) -> Result<Briefs, CaptainError> {
        let only = match own {
            Some(own) => self.worktrees.only_texts(Path::new(path), &own.base).await,
            None => Vec::new(),
        };
        // Texts do not run: there is nothing to make go wrong.
        let breaks = match breaks {
            Some(b) if only.is_empty() || self.is_careful(task)? => Some(b),
            _ => None,
        };
        let mut judge = self
            .brief_at(task, own, path, commands, breaks.is_none() && !light)
            .await?;
        judge.push_str(&shown::of_texts(&only, &task.acceptance));
        if let Some(p) = &part {
            judge = format!("{judge}\n\n{}", p.to_judge());
        }
        Ok(Briefs {
            judge,
            breaks,
            again: part.map(added::Part::must_see),
            texts: !only.is_empty(),
            light,
        })
    }

    /// A new verification answers the last one's `verify_fail` ask: it would otherwise stay in
    /// Needs you next to the new result (`t` in the TUI re-verifies straight from that ask).
    fn supersede_fail_asks(&self, task_id: &str) -> Result<(), CaptainError> {
        let open = self.store.query(|c| {
            c.ask_all(&AskListParams {
                task_id: Some(task_id.to_owned()),
                state: Some(AskState::Open),
                ..AskListParams::default()
            })
        })?;
        for ask in open.into_iter().filter(|a| a.kind == AskKind::VerifyFail) {
            let p = DismissParams {
                id: ask.id,
                reason: Some("verified again".into()),
            };
            self.store
                .command_as("system", |c, ctx| c.ask_dismiss(ctx, &p))?;
        }
        Ok(())
    }

    /// Trial verifiers' verdicts go to their trial, not to the task (§21.2).
    pub fn plug_trials(&self, trials: Arc<crate::domains::trials::Trials>) {
        let _ = self.trials.set(trials);
    }

    /// The whole panel has answered: check the worktree, retry once if needed, else judge.
    async fn act_on(self: &Arc<Self>, task_id: &str, flight: Panel) -> Result<(), CaptainError> {
        let place = self.worktrees.place(task_id).await?;
        let state = self.worktrees.state_of(&place).await?;
        // Its verifiers have answered, but the task moved on before the verdict was acted on.
        if self.withdrawn(task_id, flight.since)? {
            return self.note_dropped(task_id);
        }
        if state != flight.before && !self.others_wrote(task_id, &place, flight.seq)? {
            if self.worker_still_working(task_id, &flight).await? {
                return Ok(());
            }
            if self.handed_early(task_id, &place, &flight, &state).await? {
                return Ok(());
            }
            if self.leader_wrote(task_id, &place, &flight, &state).await? {
                return Ok(());
            }
            // Undo it and check once more; a second offence, or a change that can't be undone
            // safely, goes to the person (#175).
            let undo = if flight.retried {
                Undo::default()
            } else {
                self.undo(task_id, &place, &flight.before).await
            };
            if !undo.done {
                return self.void(task_id, &place, undo.kept.as_ref());
            }
            if let Some(kept) = &undo.kept
                && let Err(err) = self.tell_undone(task_id, kept)
            {
                tracing::error!(task = task_id, branch = kept.branch, error = %err, "could not tell of a change undone");
            }
            if !self.reworded(task_id, flight.worded)? {
                let kept = flight.again();
                self.start_panel(task_id, flight.models, flight.brief, kept, None)
                    .await?;
                return Ok(());
            }
        }
        if self.reworded(task_id, flight.worded)? {
            return self
                .check_reworded(task_id, &flight.models, flight.since)
                .await;
        }
        if let Some(silent) = self.left_unsaid(&flight) {
            tracing::warn!(
                task = task_id,
                run = silent.id,
                "verifier ended without a verdict; asking it for one"
            );
            let kept = flight.asks();
            self.start_panel(task_id, flight.models, flight.brief, kept, Some(silent))
                .await?;
            return Ok(());
        }
        if !flight.silent.is_empty() && (!flight.retried || flight.waits()) {
            // Haiku sometimes ends its turn without the one command that matters; once more, fresh.
            tracing::warn!(
                task = task_id,
                "verifier ended without a verdict; starting it again"
            );
            let kept = flight.again();
            let brief = match &flight.stood_still {
                Some(last) => flight.brief.each(|b| progress::told_next(b, last)),
                None => flight.brief,
            };
            self.start_panel(task_id, flight.models, brief, kept, None)
                .await?;
            return Ok(());
        }
        // The worktree is as it was when the check began: this is what the verdict is about.
        self.worktrees.pin_judged(task_id, &flight.before).await;
        self.judged(task_id, &flight).await
    }
}

impl Domain for Verify {
    fn name(&self) -> &'static str {
        "verify"
    }

    fn register(self: Arc<Self>, reg: &mut Registry) -> Result<(), CaptainError> {
        let me = Arc::clone(&self);
        reg.method("task.verify", move |p: VerifyParams, _: Call| {
            let me = Arc::clone(&me);
            async move {
                me.verify(&p.id, p.model.as_deref(), p.verifiers.as_deref())
                    .await
            }
        })?;
        self.register_checks(reg)?;
        let me = Arc::clone(&self);
        reg.sync("verdict.record", move |p: RecordParams, call: &Call| {
            let run = call.caller.run.as_ref().ok_or_else(|| {
                CaptainError::new(ErrorCode::Forbidden, "verdict.record is for verifiers")
            })?;
            Ok(serde_json::json!({ "verdict": me.record_from_verifier(&run.id, &p)? }))
        })
    }

    fn start(self: Arc<Self>) -> BoxFuture<'static, Result<(), CaptainError>> {
        let me = Arc::clone(&self);
        let on_commit = self.rt.bus.on(move |b: &Committed| {
            let seen = me.pick(b);
            if !seen.is_empty() {
                tokio::spawn(Arc::clone(&me).on_seen(seen));
            }
        });
        let me = Arc::clone(&self);
        let on_run = self
            .rt
            .bus
            .on(move |RunChanged(run): &RunChanged| me.on_run_changed(run));
        let me = Arc::clone(&self);
        let on_late = self.rt.bus.on(move |CheckAgain(task): &CheckAgain| {
            let (me, task) = (Arc::clone(&me), task.clone());
            // A failure is a card.
            tokio::spawn(async move { me.verify_or_tell(&task, "late commits").await.map(|_| ()) });
        });
        let me = Arc::clone(&self);
        let on_merge = self
            .rt
            .bus
            .on(move |MergedIn(task): &MergedIn| me.drop_merged(task));
        let on_tool = self.watch_progress();
        let on_check = self.proven.listen(&self.rt.bus);
        self.lock()
            .subs
            .extend([on_commit, on_run, on_late, on_merge, on_check, on_tool]);
        Arc::clone(&self).watch_settings();
        let pending = self.saved.load();
        let missed = self.missed_handovers(&pending);
        if !pending.is_empty() || !missed.is_empty() {
            let me = Arc::clone(&self);
            tokio::spawn(async move {
                Arc::clone(&me).recover(pending).await;
                me.on_seen(missed).await;
            });
        }
        Box::pin(async { Ok(()) })
    }

    fn stop(self: Arc<Self>) -> BoxFuture<'static, ()> {
        self.lock().subs.clear();
        Box::pin(async move { self.finish_acting().await })
    }
}

/// Whether the checks, which run what agents wrote, run without a sandbox.
pub(crate) fn checks_are_free(cfg: &crate::config::DaemonConfig) -> bool {
    cfg.var("CAPTAIN_SANDBOX") == Some("0") || AgentConfig::load(&cfg.home).frees_checks()
}

/// The sandbox for verify commands (§22.5), also used by trials. None when `agents.workerLimits`
/// gives the worker none, or when `CAPTAIN_SANDBOX=0` turned every sandbox off for debugging.
pub(crate) async fn worker_jail(
    cfg: &crate::config::DaemonConfig,
    worktrees: &Worktrees,
    cwd: &Path,
) -> Jail {
    let host = cfg.vars();
    let mut jail = if checks_are_free(cfg) {
        Jail::new(host, None)
    } else {
        let paths = JailPaths {
            captain_home: cfg.home.clone(),
            socket_path: cfg.socket_path.clone(),
            git_common_dir: worktrees.common_dir(cwd).await,
            cwd: cwd.to_path_buf(),
            tmp_dirs: tmp_dirs(host),
        };
        Jail::new(host, Some(&paths))
    };
    if let Some(dirs) = worktrees.own_python(cwd, &jail.env).await {
        jail.env.insert("PYTHONPATH".into(), dirs);
    }
    let own = worktrees.own_places(cwd, &jail.env).await;
    put_places(&mut jail.env, own);
    jail
}

#[cfg(test)]
mod tests;

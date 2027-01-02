//! `lookout.*`: pages watched for the person while a switch is on. Not a task: a lookout is never
//! finished, stalled or checked, so none of the rules for tasks see it.
//!
//! `looking` opens the page (`page`), or runs the person's own script (`script`), or takes what a job
//! outside handed in (`reported`), every few minutes and compares it with the last time (`lines`);
//! a model (`judging`) hears only of what changed. For what the person wants to be called for, another
//! finds out more (`triage`) before the card (`calling`). One that says what to do each time gives each
//! thing to an agent instead (`starting`). `files` keeps lookouts in step with YAML
//! files that another program wrote.

mod calling;
mod cards;
mod files;
mod judging;
mod lines;
mod looking;
mod page;
mod reported;
mod script;
mod signing_in;
mod starting;
mod triage;

use std::path::Path;
use std::sync::Arc;

use captain_core::domains::lookouts::{
    AddParams, GetParams, LookoutRef, ReportParams, SetParams, Taught, TeachParams,
};
use captain_protocol::{CaptainError, ErrorCode, Role};
use serde::Deserialize;

use self::looking::Looker;
use super::browser::forget_profile;
use super::git::repo_guard;
use super::workspace_config;
use crate::domain::{BoxFuture, Call, Domain, Registry};
use crate::runtime::Runtime;
use crate::store::Store;

#[derive(Debug)]
pub struct LookoutPost {
    store: Arc<Store>,
    looker: Arc<Looker>,
}

impl LookoutPost {
    #[must_use]
    pub fn new(rt: &Arc<Runtime>, store: &Arc<Store>) -> Arc<Self> {
        Arc::new(Self {
            store: Arc::clone(store),
            looker: Looker::new(rt, store),
        })
    }

    /// The one that is meant, by its whole id.
    fn whole(&self, id: &str) -> Result<String, CaptainError> {
        Ok(self.looker.get(id)?.lookout.id)
    }

    /// The folder of the repository it may look for a cause in.
    fn repo(&self, named: Option<&str>, call: &Call) -> Result<Option<String>, CaptainError> {
        let Some(named) = named else {
            return Ok(None);
        };
        let cfg = &self.looker.rt.config;
        let workspace = workspace_config::workspace(cfg);
        let dir = repo_guard::repo_dir(&workspace, named);
        let no = |why: String| Err(CaptainError::new(ErrorCode::Validation, why));
        if !dir.join(".git").exists() {
            return no(format!("{} is no repository", dir.display()));
        }
        let outside = repo_guard::outside_workspace(&workspace, &cfg.home, &dir);
        if call.caller.kind != Role::User && outside.is_some() {
            return no(format!("{} is outside the workspace", dir.display()));
        }
        Ok(Some(dir.to_string_lossy().into_owned()))
    }

    fn script(&self, named: Option<&str>) -> Result<Option<String>, CaptainError> {
        named
            .map(|s| script::checked(self.looker.rt.config.var("HOME").map(Path::new), s))
            .transpose()
    }

    async fn remove(&self, p: LookoutRef, call: Call) -> Result<LookoutRef, CaptainError> {
        let seen = self.looker.get(&p.id)?;
        // A browser that is open on its profile would write it again.
        let _turn = self.looker.turn.lock().await;
        if self.looker.is_signing_in(&seen.lookout.id) {
            return Err(
                CaptainError::new(ErrorCode::Conflict, "its sign-in window is open")
                    .with_hint("close that window first"),
            );
        }
        let gone = self
            .store
            .command(&call, |c, ctx| c.lookout_remove(ctx, &p))?;
        if call.opts.dry_run {
            return Ok(gone);
        }
        let asks = (seen.sightings.iter().map(|s| s.seen.ask_id.as_deref())).chain([seen
            .lookout
            .blind
            .as_ref()
            .and_then(|b| b.ask_id.as_deref())]);
        for ask in asks {
            self.looker.close(ask, "its lookout was removed")?;
        }
        forget_profile(&self.looker.rt, &gone.id);
        Ok(gone)
    }
}

#[derive(Debug, Deserialize)]
struct NoParams {}

impl Domain for LookoutPost {
    fn name(&self) -> &'static str {
        "lookouts"
    }

    fn register(self: Arc<Self>, reg: &mut Registry) -> Result<(), CaptainError> {
        let me = Arc::clone(&self);
        reg.sync("lookout.list", move |_: NoParams, _: &Call| {
            me.store.query(captain_core::Core::lookout_list)
        })?;
        let me = Arc::clone(&self);
        reg.sync("lookout.get", move |p: GetParams, _: &Call| {
            me.store.query(|c| c.lookout_get(&p))
        })?;
        let me = Arc::clone(&self);
        reg.sync("lookout.add", move |mut p: AddParams, call: &Call| {
            p.repo = me.repo(p.repo.as_deref(), call)?;
            p.script = me.script(p.script.as_deref())?;
            if p.script.is_none() && !p.reported && p.url.is_empty() && p.then.is_none() {
                return Err(CaptainError::new(
                    ErrorCode::Validation,
                    "it needs a page (--url), a script (--script) or a job that reports (--reported); or, with --then, something that sets it off",
                ));
            }
            me.store.command(call, |c, ctx| c.lookout_add(ctx, &p))
        })?;
        let me = Arc::clone(&self);
        reg.sync("lookout.report", move |p: ReportParams, call: &Call| {
            me.looker.take(p, call)
        })?;
        let me = Arc::clone(&self);
        reg.sync("lookout.set", move |mut p: SetParams, call: &Call| {
            p.repo = me.repo(p.repo.as_deref(), call)?;
            p.script = me.script(p.script.as_deref())?;
            let before = me.looker.get(&p.id)?.lookout;
            let set = me.store.command(call, |c, ctx| c.lookout_set(ctx, &p))?;
            if !call.opts.dry_run {
                me.looker.was_set(&before, &set.lookout)?;
            }
            Ok(set)
        })?;
        let me = Arc::clone(&self);
        reg.sync("lookout.teach", move |p: TeachParams, call: &Call| {
            let taught = me.store.command(call, |c, ctx| c.lookout_teach(ctx, &p))?;
            let s = &taught.sighting;
            if s.taught == Some(Taught::Quiet) && !call.opts.dry_run {
                me.looker
                    .close(s.seen.ask_id.as_deref(), "not to be called for")?;
            }
            Ok(taught)
        })?;
        let me = Arc::clone(&self);
        reg.method("lookout.fire", move |p: starting::FireParams, _: Call| {
            let me = Arc::clone(&me);
            async move { me.looker.fire(p).await }
        })?;
        let me = Arc::clone(&self);
        reg.method("lookout.look", move |p: LookoutRef, _: Call| {
            let me = Arc::clone(&me);
            async move {
                let id = me.whole(&p.id)?;
                me.looker.look(&id).await?;
                me.store
                    .query(|c| c.lookout_get(&GetParams { id, limit: None }))
            }
        })?;
        let me = Arc::clone(&self);
        reg.method("lookout.signIn", move |p: LookoutRef, _: Call| {
            let me = Arc::clone(&me);
            async move {
                let id = me.whole(&p.id)?;
                me.looker.sign_in(&id).await
            }
        })?;
        reg.method("lookout.remove", move |p: LookoutRef, call: Call| {
            let me = Arc::clone(&self);
            async move { me.remove(p, call).await }
        })
    }

    fn start(self: Arc<Self>) -> BoxFuture<'static, Result<(), CaptainError>> {
        if self.looker.rt.config.flag("CAPTAIN_LOOKOUTS") {
            tokio::spawn(Arc::clone(&self.looker).run());
        }
        Box::pin(async { Ok(()) })
    }
}

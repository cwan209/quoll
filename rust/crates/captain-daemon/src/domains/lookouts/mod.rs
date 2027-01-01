//! `lookout.*`: pages watched for the person, for good. Not a task: a lookout is never finished,
//! stalled or checked, so none of the rules for tasks see it.

use std::sync::Arc;

use captain_core::domains::lookouts::{AddParams, GetParams, LookoutRef, SetParams, TeachParams};
use captain_protocol::CaptainError;
use serde::Deserialize;

use crate::domain::{BoxFuture, Call, Domain, Registry};
use crate::store::Store;

#[derive(Debug)]
pub struct LookoutPost {
    store: Arc<Store>,
}

impl LookoutPost {
    #[must_use]
    pub fn new(store: &Arc<Store>) -> Arc<Self> {
        Arc::new(Self {
            store: Arc::clone(store),
        })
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
        reg.sync("lookout.add", move |p: AddParams, call: &Call| {
            me.store.command(call, |c, ctx| c.lookout_add(ctx, &p))
        })?;
        let me = Arc::clone(&self);
        reg.sync("lookout.set", move |p: SetParams, call: &Call| {
            me.store.command(call, |c, ctx| c.lookout_set(ctx, &p))
        })?;
        let me = Arc::clone(&self);
        reg.sync("lookout.teach", move |p: TeachParams, call: &Call| {
            me.store.command(call, |c, ctx| c.lookout_teach(ctx, &p))
        })?;
        reg.sync("lookout.remove", move |p: LookoutRef, call: &Call| {
            self.store.command(call, |c, ctx| c.lookout_remove(ctx, &p))
        })
    }

    fn start(self: Arc<Self>) -> BoxFuture<'static, Result<(), CaptainError>> {
        Box::pin(async { Ok(()) })
    }
}

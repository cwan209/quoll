//! `captain.find`, `captain.days` and `captain.since` (1.112): finding a place in the old chat.

use std::sync::Arc;

use captain_core::{CaptainFindParams, CaptainSinceParams, Core};
use captain_protocol::CaptainError;

use super::Captain;
use crate::domain::{Call, Registry};

#[derive(serde::Deserialize)]
struct Nothing {}

pub fn register(reg: &mut Registry, captain: &Arc<Captain>) -> Result<(), CaptainError> {
    let c = Arc::clone(captain);
    reg.sync("captain.find", move |p: CaptainFindParams, _: &Call| {
        c.store.query(|c| c.captain_find(&p))
    })?;
    let c = Arc::clone(captain);
    reg.sync("captain.days", move |_: Nothing, _: &Call| {
        c.store.query(Core::captain_days)
    })?;
    let c = Arc::clone(captain);
    reg.sync("captain.since", move |p: CaptainSinceParams, _: &Call| {
        c.store.query(|c| c.captain_since(&p))
    })
}

//! The tasks with their derived fields: all of them, those still in use, or the trees somebody asks
//! about. Each is worked out from the database and kept until the next write.

use std::cell::RefCell;
use std::sync::Arc;

use rusqlite::Connection;

use super::derive::derive_nodes;
use super::queries::{TaskNodes, derive_input};
use super::scope::Scope;
use crate::error::OrInternal;
use crate::{Core, Result};

type Kept = RefCell<Option<((u64, i64), TaskNodes)>>;

/// The tasks as last derived, and the state of the database they were derived from. Archived tasks
/// stay in `all`, so it only grows: with 6,000 of them deriving it took 0.1 s, and the daemon asked
/// for it many times for each event (exploratory test, 12/27). `live` leaves those out.
#[derive(Default)]
pub(crate) struct NodesCache {
    all: Kept,
    live: Kept,
}

/// Changes with every write: rows this connection changed, and commits of any other one. A write
/// that is rolled back counts too, which only costs a derivation.
fn written(conn: &Connection) -> Result<(u64, i64)> {
    let mut others = conn.prepare_cached("PRAGMA data_version").or_internal()?;
    let others = others.query_row([], |r| r.get(0)).or_internal()?;
    Ok((conn.total_changes(), others))
}

impl Core {
    /// Every task with its derived fields, by id, those archived long ago too. Whoever needs only
    /// what is still in use, or only some trees, asks [`Core::task_nodes_live`] or
    /// [`Core::task_nodes_around`].
    pub fn task_nodes(&self) -> Result<TaskNodes> {
        self.keep(&self.nodes.all, || Ok(Scope::ALL))
    }

    /// Every task that is not archived, and all that is linked to one of them. No agent works on an
    /// archived one.
    pub fn task_nodes_live(&self) -> Result<TaskNodes> {
        if let Some(nodes) = self.fresh(&self.nodes.all)? {
            return Ok(nodes);
        }
        self.keep(&self.nodes.live, || Scope::live(&self.conn))
    }

    /// At least the whole trees of `ids`, and of every task linked to one of them. An id that is no
    /// task is left out.
    pub fn task_nodes_around(&self, ids: &[&str]) -> Result<TaskNodes> {
        if let Some(nodes) = self.fresh_with(ids)? {
            return Ok(nodes);
        }
        self.nodes_in(&Scope::of_all(&self.conn, ids)?)
    }

    /// At least the tasks in `scope`: just those when the forest would have to be derived anew,
    /// which is after every write.
    pub(super) fn nodes_in(&self, scope: &Scope) -> Result<TaskNodes> {
        if scope.is_all() {
            return self.task_nodes();
        }
        match self.fresh(&self.nodes.all)? {
            Some(nodes) => Ok(nodes),
            None => Ok(Arc::new(derive_nodes(&derive_input(&self.conn, scope)?))),
        }
    }

    /// What is kept, if nothing was written since.
    fn fresh(&self, kept: &Kept) -> Result<Option<TaskNodes>> {
        let now = written(&self.conn)?;
        let kept = kept.borrow();
        Ok(kept
            .as_ref()
            .filter(|(at, _)| *at == now)
            .map(|(_, nodes)| Arc::clone(nodes)))
    }

    /// The same, if it has all of `ids`: with a task, `live` has everything linked to it.
    fn fresh_with(&self, ids: &[&str]) -> Result<Option<TaskNodes>> {
        if let Some(nodes) = self.fresh(&self.nodes.all)? {
            return Ok(Some(nodes));
        }
        let live = self.fresh(&self.nodes.live)?;
        Ok(live.filter(|nodes| ids.iter().all(|id| nodes.contains_key(*id))))
    }

    fn keep(&self, kept: &Kept, scope: impl FnOnce() -> Result<Scope>) -> Result<TaskNodes> {
        if let Some(nodes) = self.fresh(kept)? {
            return Ok(nodes);
        }
        let now = written(&self.conn)?;
        let nodes = Arc::new(derive_nodes(&derive_input(&self.conn, &scope()?)?));
        *kept.borrow_mut() = Some((now, Arc::clone(&nodes)));
        Ok(nodes)
    }
}

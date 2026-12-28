//! Installs before a start. The scheduler starts agents one after another, and each start did its
//! install: of three subtasks that could go side by side, the last began after three installs and
//! its leader's, and so did every other task (measured 12/28: 17, 35 and 44 s with installs of 8 s).
//! An install runs beside the scheduler now, and holds the slot of the worker it is for.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio::task::JoinHandle;

use super::{Leaders, Scheduler};

/// An install that nobody waits for yet.
#[derive(Debug)]
pub(super) struct Begun {
    task: String,
    ends: JoinHandle<()>,
}

impl Leaders {
    /// Whether an agent of the task has to wait for an install, begun here if need be. A pass follows
    /// once it is over.
    pub(super) async fn installs_first(&self, task: &str, worker: bool) -> bool {
        let rc = self.rt.run_control();
        if rc.is_preparing(task) {
            return true;
        }
        let Some(ends) = rc.install_first(task).await else {
            return false;
        };
        let mut st = self.lock();
        if worker {
            st.installing.insert(task.to_owned());
        }
        st.begun.push(Begun {
            task: task.to_owned(),
            ends,
        });
        true
    }
}

impl Scheduler {
    /// Workers that will start once their dependencies are there.
    pub(super) fn installing(&self) -> usize {
        self.leaders.lock().installing.len()
    }

    /// A pass right after each install that was begun, unless one is due anyway.
    pub(super) fn follow_installs(self: &Arc<Self>) {
        let begun = std::mem::take(&mut self.leaders.lock().begun);
        for Begun { task, ends } in begun {
            let me = Arc::clone(self);
            tokio::spawn(async move {
                let _ = ends.await;
                me.leaders.lock().installing.remove(&task);
                let last = me.passed.load(Ordering::Relaxed);
                if last == me.pokes.load(Ordering::Relaxed) {
                    me.turn().await;
                }
            });
        }
    }
}

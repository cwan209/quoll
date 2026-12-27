//! Several tasks run the person's checks at once, and install at once, on one machine. A suite that
//! starts a server on a fixed port (or uses one database) then fails for all but the first, and good
//! work went back to its worker (exploratory test, 12/27). They are not queued, which would hold up
//! every task for the few that collide: a command that failed beside another one has to fail alone too.

use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::RwLock;

/// Commands of one kind.
#[derive(Debug, Default)]
pub struct Beside {
    /// Shared by the commands that run beside each other, held alone by one that is run again.
    turn: RwLock<()>,
    now: AtomicU64,
    started: AtomicU64,
}

/// Ends also when the check is dropped.
struct Counted<'a>(&'a AtomicU64);

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Beside {
    /// What comes of `run`, once more alone when it failed (`ok`) beside another one.
    pub async fn or_alone<T, F>(&self, run: impl Fn() -> F, ok: impl Fn(&T) -> bool) -> T
    where
        F: Future<Output = T>,
    {
        let (out, met) = self.with_others(run()).await;
        if ok(&out) || !met {
            return out;
        }
        tracing::info!("a command failed beside another one: once more, alone");
        self.alone(run()).await
    }

    /// What came of `command`, and whether another one ran during any of it.
    async fn with_others<T>(&self, command: impl Future<Output = T>) -> (T, bool) {
        let _turn = self.turn.read().await;
        let others = self.now.fetch_add(1, Ordering::SeqCst);
        let _counted = Counted(&self.now);
        let mine = self.started.fetch_add(1, Ordering::SeqCst) + 1;
        let out = command.await;
        let met = others > 0 || self.started.load(Ordering::SeqCst) != mine;
        (out, met)
    }

    /// Once those under way have ended; others wait for it.
    pub async fn alone<T>(&self, command: impl Future<Output = T>) -> T {
        let _turn = self.turn.write().await;
        command.await
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::sleep;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn it_knows_who_ran_beside_whom() {
        let b = Beside::default();
        // Its time begins when it is waited for, not here.
        let takes = |ms| async move { sleep(Duration::from_millis(ms)).await };
        let later = async {
            takes(5).await;
            b.with_others(takes(20)).await.1
        };
        assert_eq!(
            tokio::join!(b.with_others(takes(10)), later),
            (((), true), true)
        );
        assert!(
            !b.with_others(takes(10)).await.1,
            "nobody else is there now"
        );
        // Dropped in the middle, it is not there either.
        let cut = tokio::time::timeout(Duration::from_millis(1), b.with_others(takes(10))).await;
        assert!(cut.is_err());
        assert!(!b.with_others(takes(10)).await.1);
        let started = tokio::time::Instant::now();
        tokio::join!(
            b.with_others(takes(10)),
            b.alone(takes(10)),
            b.with_others(takes(10))
        );
        assert_eq!(started.elapsed().as_millis(), 30, "one after the other");
    }
}

//! The write side of a client connection.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use captain_protocol::frame::encode_frame;
use captain_protocol::terminal::{TerminalFrameType, encode_terminal_frame};
use captain_protocol::{CaptainError, ErrorBody};
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;

use super::connection::MAX_BACKLOG;

pub(super) enum Out {
    Bytes(Vec<u8>),
    /// Flush what is queued, then close.
    End,
}

/// The connection's write side: a queue drained by one writer task, with the queued byte count
/// as the backpressure signal.
#[derive(Clone)]
pub(super) struct Outbox {
    pub(super) tx: mpsc::UnboundedSender<Out>,
    pub(super) queued: Arc<AtomicUsize>,
    /// Told after each frame the peer took.
    pub(super) drained: Arc<Notify>,
    pub(super) ended: Arc<AtomicBool>,
}

impl Outbox {
    pub(super) fn bytes(&self, b: Vec<u8>) {
        if self.ended.load(Ordering::SeqCst) {
            return;
        }
        self.queued.fetch_add(b.len(), Ordering::SeqCst);
        let _ = self.tx.send(Out::Bytes(b));
    }

    pub(super) fn frame(&self, frame: &Value) {
        match encode_frame(frame) {
            Ok(b) => self.bytes(b),
            Err(e) => tracing::error!(error = %e, "could not encode a server frame"),
        }
    }

    /// A call's answer. One that can't be sent becomes an error: the client waits for a frame with
    /// this id, for good if none comes.
    pub(super) fn answer(&self, id: u64, method: &str, result: Result<Value, ErrorBody>) {
        let frame = match result {
            Ok(result) => json!({ "t": "res", "id": id, "ok": true, "result": result }),
            Err(error) => json!({ "t": "res", "id": id, "ok": false, "error": error }),
        };
        match encode_frame(&frame) {
            Ok(b) => self.bytes(b),
            Err(e) => {
                tracing::error!(error = %e, method, "could not send an answer");
                let error = CaptainError::new(
                    e.code(),
                    format!(
                        "the answer to {method} is too large to send: {}",
                        e.body.message
                    ),
                )
                .with_hint("ask for less: one task, a smaller limit or, for task.tree, maxText");
                self.frame(&json!({ "t": "res", "id": id, "ok": false, "error": error.body }));
            }
        }
    }

    pub(super) fn terminal(&self, kind: TerminalFrameType, payload: &[u8]) {
        match encode_terminal_frame(kind, payload) {
            Ok(b) => self.bytes(b),
            Err(e) => tracing::error!(error = %e, "could not encode a terminal frame"),
        }
    }

    pub(super) fn end(&self) {
        if !self.ended.swap(true, Ordering::SeqCst) {
            let _ = self.tx.send(Out::End);
        }
    }

    pub(super) fn backlog(&self) -> usize {
        self.queued.load(Ordering::SeqCst)
    }

    /// Waits until the peer has read most of what is queued for it. A peer that asks and does not
    /// read would otherwise have every answer kept in memory.
    pub(super) async fn room(&self, closed: &CancellationToken) {
        while self.backlog() > MAX_BACKLOG && !closed.is_cancelled() {
            tokio::select! {
                () = self.drained.notified() => {}
                () = closed.cancelled() => {}
            }
        }
    }

    pub(super) fn reject(&self, error: &ErrorBody) {
        self.frame(&json!({ "t": "reject", "error": error }));
        self.end();
    }
}

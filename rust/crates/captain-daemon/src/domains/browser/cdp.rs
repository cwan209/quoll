//! A Chrome `DevTools` Protocol connection over `--remote-debugging-pipe` (fds 3 and 4, one JSON
//! message per NUL-terminated chunk). A pipe rather than a debugging port: a port on 127.0.0.1
//! would let any process of the user (an agent's shell) drive the browser past every guard here.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use captain_protocol::{CaptainError, ErrorCode};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::pipe;
use tokio::sync::{broadcast, mpsc, oneshot};

/// How long to wait for an answer.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// A page on a very busy computer (load 100, Mac mini 12/25) answers within this, a stuck one
    /// never does.
    pub page: Duration,
    /// A page that left the call before unanswered: a click is many calls.
    pub silent: Duration,
    /// `Page.navigate` answers once the server did, and a dev server compiles the page first.
    pub load: Duration,
    /// Chrome's own process: it answers at any load, or it is dead.
    pub pulse: Duration,
    /// Its first answer comes once it is up, and on a loaded computer the profile and its processes
    /// took longer than an ordinary answer may (black-box suite, 12/30). A Chrome that dies while it
    /// starts closes the pipe, which ends the wait at once.
    pub start: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            page: Duration::from_secs(15),
            silent: Duration::from_secs(3),
            load: Duration::from_secs(45),
            pulse: Duration::from_secs(10),
            start: Duration::from_secs(45),
        }
    }
}

/// A message Chrome sent on its own: `method`, `params`, and the target session it came from.
#[derive(Debug, Clone)]
pub struct CdpEvent {
    pub method: String,
    pub params: Arc<Value>,
    pub session: Option<String>,
}

type Pending = HashMap<u64, oneshot::Sender<Result<Value, String>>>;

pub struct Cdp {
    out: mpsc::UnboundedSender<Vec<u8>>,
    pending: Mutex<Pending>,
    /// Pages (by session) that left a call unanswered and said nothing since.
    silent: Mutex<HashSet<String>>,
    next: AtomicU64,
    events: broadcast::Sender<CdpEvent>,
    closed: AtomicBool,
    limits: Limits,
}

impl std::fmt::Debug for Cdp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cdp")
            .field("closed", &self.closed.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

const NO_ANSWER: &str = "no answer from the page";

/// Whether a call failed because its page said nothing.
#[must_use]
pub fn unanswered(e: &CaptainError) -> bool {
    e.body.message.ends_with(NO_ANSWER)
}

fn exited() -> CaptainError {
    cdp_error("the browser has exited").with_hint("capi browser open <url> starts it again")
}

fn cdp_error(msg: impl Into<String>) -> CaptainError {
    CaptainError::new(ErrorCode::Internal, msg)
}

impl Cdp {
    /// Start reading and writing: `to_chrome` is Chrome's fd 3, `from_chrome` its fd 4.
    pub fn start(
        to_chrome: pipe::Sender,
        from_chrome: pipe::Receiver,
        limits: Limits,
    ) -> Arc<Self> {
        let (out, rx) = mpsc::unbounded_channel();
        // Screencast frames are large and frequent; a slow listener lags rather than blocks.
        let (events, _) = broadcast::channel(4096);
        let me = Arc::new(Self {
            out,
            pending: Mutex::new(HashMap::new()),
            silent: Mutex::new(HashSet::new()),
            next: AtomicU64::new(1),
            events,
            closed: AtomicBool::new(false),
            limits,
        });
        tokio::spawn(write_loop(to_chrome, rx));
        tokio::spawn(read_loop(Arc::downgrade(&me), from_chrome));
        me
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CdpEvent> {
        self.events.subscribe()
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    fn frame(id: u64, method: &str, params: Value, session: Option<&str>) -> Vec<u8> {
        let mut m = Map::new();
        m.insert("id".into(), json!(id));
        m.insert("method".into(), json!(method));
        m.insert("params".into(), params);
        if let Some(s) = session {
            m.insert("sessionId".into(), json!(s));
        }
        let mut bytes = Value::Object(m).to_string().into_bytes();
        bytes.push(0);
        bytes
    }

    /// Send and wait for Chrome's answer.
    pub async fn call(
        &self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value, CaptainError> {
        let limit = match session {
            _ if method == "Page.navigate" => self.limits.load,
            Some(s) if self.is_silent(s) => self.limits.silent,
            _ => self.limits.page,
        };
        self.call_within(limit, method, params, session).await
    }

    /// Waits until a Chrome that was just started is there.
    pub async fn comes_up(&self) -> Result<(), CaptainError> {
        let limit = self.limits.start;
        let version = self.call_within(limit, "Browser.getVersion", json!({}), None);
        match version.await {
            Err(e) if unanswered(&e) => Err(cdp_error(format!(
                "it was not up after {} s, as on a very busy computer: run the same command again",
                limit.as_secs()
            ))),
            r => r.map(drop),
        }
    }

    async fn call_within(
        &self,
        limit: Duration,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value, CaptainError> {
        if self.is_closed() {
            return Err(exited());
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, tx);
        if self
            .out
            .send(Self::frame(id, method, params, session))
            .is_err()
        {
            self.forget(id);
            return Err(exited());
        }
        let loads = method == "Page.navigate";
        match tokio::time::timeout(limit, rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            // Its page or another agent closed the tab in the middle of this command.
            Ok(Ok(Err(msg))) if msg.contains("with given id") && msg.contains("found") => Err(
                CaptainError::new(ErrorCode::NotFound, "the tab was closed meanwhile")
                    .with_hint("capi browser list shows the open tabs"),
            ),
            Ok(Ok(Err(_))) if self.is_closed() => Err(exited()),
            Ok(Ok(Err(msg))) => Err(cdp_error(format!("{method}: {msg}"))),
            Ok(Err(_)) => Err(exited()),
            Err(_) => {
                self.forget(id);
                if let Some(s) = session.filter(|_| !loads) {
                    self.silent().insert(s.to_owned());
                }
                Err(if loads {
                    cdp_error("the page's server did not answer").with_hint(
                        "see the output of the dev server; capi browser goto tries again",
                    )
                } else {
                    cdp_error(format!("{method}: {NO_ANSWER}")).with_hint(
                        "a script of the page may never end, or this computer is very busy: capi browser reload or goto starts the page afresh",
                    )
                })
            }
        }
    }

    fn silent(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.silent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_silent(&self, session: &str) -> bool {
        self.silent().contains(session)
    }

    /// Asks Chrome itself, not a page. Without an answer it counts as gone: every call that waits
    /// fails at once, and the next `browser open` starts another.
    pub async fn check_pulse(&self) {
        let version = self.call("Browser.getVersion", json!({}), None);
        if tokio::time::timeout(self.limits.pulse, version)
            .await
            .is_err()
        {
            self.give_up();
        }
    }

    pub fn give_up(&self) {
        tracing::warn!("the browser does not answer: giving it up");
        self.close();
    }

    /// Whether a page still says something.
    pub async fn page_answers(&self, session: &str) -> bool {
        let one = json!({ "expression": "1" });
        let call = self.call("Runtime.evaluate", one, Some(session));
        let r = tokio::time::timeout(self.limits.silent, call).await;
        r.is_ok_and(|r| r.is_ok())
    }

    /// Send without waiting (request interception must not hold the event loop).
    pub fn send(&self, method: &str, params: Value, session: Option<&str>) {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let _ = self.out.send(Self::frame(id, method, params, session));
    }

    fn forget(&self, id: u64) {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
    }

    fn dispatch(&self, msg: &[u8]) {
        let Some(Value::Object(mut m)) = read(msg) else {
            tracing::warn!("browser sent a message that is not JSON");
            return;
        };
        let session = m
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(id) = m.get("id").and_then(Value::as_u64) {
            if let Some(s) = &session {
                self.silent().remove(s);
            }
            let Some(tx) = self
                .pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id)
            else {
                return;
            };
            let answer = match m.remove("error") {
                Some(e) => Err(e
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error")
                    .to_owned()),
                None => Ok(m.remove("result").unwrap_or(Value::Null)),
            };
            let _ = tx.send(answer);
            return;
        }
        if let Some(Value::String(method)) = m.remove("method") {
            let params = m.remove("params").unwrap_or(Value::Null);
            let _ = self.events.send(CdpEvent {
                method,
                params: Arc::new(params),
                session,
            });
        }
    }

    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let pending =
            std::mem::take(&mut *self.pending.lock().unwrap_or_else(PoisonError::into_inner));
        for (_, tx) in pending {
            let _ = tx.send(Err("the browser has exited".to_owned()));
        }
        let _ = self.events.send(CdpEvent {
            method: "Quoll.closed".into(),
            params: Arc::new(Value::Null),
            session: None,
        });
    }
}

/// One message of Chrome. Its strings are JavaScript's, which may hold half a character: a photo a
/// page uploads (`postData` is its bytes as text), or a text a page cut through an emoji. serde
/// refuses those, and a message left out is a request held for ever.
fn read(msg: &[u8]) -> Option<Value> {
    serde_json::from_slice(msg)
        .or_else(|_| serde_json::from_slice(&mend_halves(msg)))
        .ok()
}

/// Every `\uD800`-`\uDFFF` without its other half becomes `\uFFFD`.
fn mend_halves(msg: &[u8]) -> Vec<u8> {
    let unit = |at: usize| {
        let hex = msg.get(at..at + 6)?.strip_prefix(b"\\u")?;
        u16::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
    };
    let mut out = Vec::with_capacity(msg.len());
    let mut at = 0;
    while at < msg.len() {
        let low = |u: Option<u16>| u.is_some_and(|u| (0xDC00..0xE000).contains(&u));
        let len = match unit(at) {
            Some(0xD800..0xDC00) if low(unit(at + 6)) => 12,
            Some(0xD800..0xE000) => {
                out.extend_from_slice(b"\\uFFFD");
                at += 6;
                continue;
            }
            Some(_) => 6,
            // `\\u` is a backslash and the letter u.
            None if msg[at] == b'\\' => 2,
            None => 1,
        };
        let end = (at + len).min(msg.len());
        out.extend_from_slice(&msg[at..end]);
        at = end;
    }
    out
}

async fn write_loop(mut w: pipe::Sender, mut rx: mpsc::UnboundedReceiver<Vec<u8>>) {
    while let Some(bytes) = rx.recv().await {
        if w.write_all(&bytes).await.is_err() {
            break;
        }
    }
}

async fn read_loop(me: std::sync::Weak<Cdp>, mut r: pipe::Receiver) {
    let mut buf: Vec<u8> = Vec::with_capacity(64 * 1024);
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let n = match r.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let Some(cdp) = me.upgrade() else { return };
        let mut start = buf.len();
        buf.extend_from_slice(&chunk[..n]);
        // Look for NULs only in what just arrived.
        while let Some(pos) = buf[start..].iter().position(|b| *b == 0) {
            let end = start + pos;
            cdp.dispatch(&buf[..end]);
            buf.drain(..=end);
            start = 0;
        }
    }
    if let Some(cdp) = me.upgrade() {
        cdp.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader};

    /// Hourly run, 12/30: "Browser.getVersion: no answer from the page", and no page was open yet.
    #[tokio::test]
    async fn a_browser_may_take_longer_to_come_up_than_to_answer() {
        let ms = Duration::from_millis;
        let started = |comes_after: Duration, start: Duration| {
            let (to_chrome, from_us) = pipe::pipe().unwrap();
            let (mut to_us, from_chrome) = pipe::pipe().unwrap();
            tokio::spawn(async move {
                tokio::time::sleep(comes_after).await;
                let (mut from_us, mut msg) = (BufReader::new(from_us), Vec::new());
                while from_us.read_until(0, &mut msg).await.is_ok_and(|n| n > 0) {
                    msg.pop();
                    let m: Value = serde_json::from_slice(&msg).unwrap();
                    let answer = json!({ "id": m["id"], "result": {} }).to_string() + "\0";
                    to_us.write_all(answer.as_bytes()).await.unwrap();
                    msg.clear();
                }
            });
            let limits = Limits {
                page: ms(50),
                start,
                ..Limits::default()
            };
            Cdp::start(to_chrome, from_chrome, limits)
        };
        let slow = started(ms(300), ms(20_000));
        slow.comes_up().await.unwrap();
        let never = started(ms(60_000), ms(100));
        let e = never.comes_up().await.unwrap_err();
        assert!(e.body.message.contains("not up after"), "{e:?}");
        assert!(!e.body.message.contains("page"), "{e:?}");
    }

    #[test]
    fn a_message_with_half_a_character_is_still_read() {
        let text = |msg: &str| {
            read(msg.as_bytes()).unwrap()["a"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(text(r#"{"a":"x\ud83dy\udc00"}"#), "x\u{fffd}y\u{fffd}");
        assert_eq!(
            text(r#"{"a":"\ud83d\ud83d\ude00\ud83d"}"#),
            "\u{fffd}😀\u{fffd}"
        );
        assert_eq!(
            text(r#"{"a":"\\ud83d \"\ud83d\\"}"#),
            "\\ud83d \"\u{fffd}\\"
        );
        assert_eq!(text(r#"{"a":"é\ud83d\u00e9"}"#), "é\u{fffd}é");
        assert!(read(br#"{"a":"\ud8"#).is_none());
    }
}

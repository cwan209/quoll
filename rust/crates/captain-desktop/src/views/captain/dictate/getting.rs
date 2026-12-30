//! Getting the speech model, once: 850 MB, so only after the person said yes.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use captain_voice::model::{Error, Source};

use crate::tf;

/// How often the line says how far it is.
const TELL: Duration = Duration::from_secs(1);

pub enum Got {
    Bytes(u64),
    End(Result<(), Error>),
}

/// Downloads on a thread of its own; it stops when `stop` is set or nobody listens any more.
pub fn get(model: Source, dir: &Path, stop: Arc<AtomicBool>) -> async_channel::Receiver<Got> {
    let (tell, news) = async_channel::unbounded();
    let dir = dir.to_owned();
    std::thread::spawn(move || {
        let mut told: Option<Instant> = None;
        let end = model.fetch(&dir, &mut |have| {
            if told.is_none_or(|t| t.elapsed() >= TELL) {
                told = Some(Instant::now());
                let _ = tell.try_send(Got::Bytes(have));
            }
            !stop.load(Ordering::Relaxed) && !tell.is_closed()
        });
        let _ = tell.try_send(Got::End(end.map(|_| ())));
    });
    news
}

/// Why it is not there, with the way round a network that does not let it through.
pub fn failed(e: &Error, model: Source, dir: &Path) -> Option<String> {
    let (url, dir) = (model.url, dir.display());
    match e {
        Error::Stopped => None,
        Error::Disk(e) => Some(tf!(
            "语音模型没存下来：{}",
            "The speech model could not be saved: {}",
            e
        )),
        Error::Net(_) | Error::Wrong => Some(tf!(
            "语音模型没下载成（{}）。再点一次麦克风会接着下。如果这里的网络不让下，在别处下好这个文件，放进 {}：{}",
            "The speech model was not downloaded ({}). Click the microphone to go on. If this network does not let it through, get this file elsewhere and put it into {}: {}",
            e,
            dir,
            url
        )),
    }
}

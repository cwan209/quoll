//! The speech model's file: where it is, and getting it once.

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Qwen3-ASR 0.6B (Apache-2.0), converted for transcribe.cpp. The address names one commit, so the
/// file behind it stays the one that was tried.
pub const MODEL: Source = Source {
    url: "https://huggingface.co/handy-computer/Qwen3-ASR-0.6B-gguf/resolve/7e7c69a577fa2725dfedbe34b5e999336e30a19b/Qwen3-ASR-0.6B-Q8_0.gguf",
    file: "Qwen3-ASR-0.6B-Q8_0.gguf",
    bytes: 850_423_456,
    sha256: "f081b2d5e23bd669d92cc331d722a8a0681943b8e6f34b48996fd5c319b5acd8",
};

/// How long a server may stay silent before the download counts as broken off.
const SILENCE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy)]
pub struct Source {
    pub url: &'static str,
    pub file: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Net(String),
    #[error("{0}")]
    Disk(#[from] io::Error),
    /// Not the file that was asked for, e.g. the sign-in page of a company's proxy.
    #[error("the downloaded file is not the speech model")]
    Wrong,
    #[error("stopped")]
    Stopped,
}

impl Source {
    /// The file in `dir` when it is there whole. It gets its name only after its content was
    /// checked, so its size is enough here.
    #[must_use]
    pub fn ready(&self, dir: &Path) -> Option<PathBuf> {
        let path = dir.join(self.file);
        let whole = fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == self.bytes);
        whole.then_some(path)
    }

    /// Downloads the file into `dir`, going on where an earlier try stopped. `progress` hears how
    /// many bytes are there and answers whether to go on.
    pub fn fetch(
        &self,
        dir: &Path,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> Result<PathBuf, Error> {
        self.fetch_from(dir, progress, open)
    }

    fn fetch_from<R: Read>(
        &self,
        dir: &Path,
        progress: &mut dyn FnMut(u64) -> bool,
        open: impl Fn(&str, u64) -> Result<(R, bool), Error>,
    ) -> Result<PathBuf, Error> {
        if let Some(path) = self.ready(dir) {
            return Ok(path);
        }
        fs::create_dir_all(dir)?;
        let part = dir.join(format!("{}.part", self.file));
        let mut have = fs::metadata(&part).map_or(0, |m| m.len());
        if have > self.bytes {
            fs::remove_file(&part)?;
            have = 0;
        }
        if have < self.bytes {
            let (body, goes_on) = open(self.url, have)?;
            let mut file = OpenOptions::new().create(true).append(true).open(&part)?;
            if !goes_on {
                file.set_len(0)?;
                have = 0;
            }
            self.copy(body, &mut file, have, progress)?;
        }
        if hash(&part)? != self.sha256 {
            // Going on from it would never end well.
            fs::remove_file(&part)?;
            return Err(Error::Wrong);
        }
        let path = dir.join(self.file);
        fs::rename(&part, &path)?;
        Ok(path)
    }

    fn copy(
        &self,
        mut body: impl Read,
        file: &mut File,
        mut have: u64,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> Result<(), Error> {
        let mut piece = vec![0; 256 * 1024];
        loop {
            if !progress(have) {
                return Err(Error::Stopped);
            }
            let n = body
                .read(&mut piece)
                .map_err(|e| Error::Net(e.to_string()))?;
            if n == 0 {
                break;
            }
            have += n as u64;
            if have > self.bytes {
                break; // not our file; the check of its content says so
            }
            file.write_all(&piece[..n])?;
        }
        file.sync_all()?;
        if have < self.bytes {
            return Err(Error::Net("the download broke off".into()));
        }
        Ok(())
    }
}

/// The body from byte `have` on, and whether the server did go on from there.
fn open(url: &str, have: u64) -> Result<(Listened, bool), Error> {
    // The system's certificates: a company network that inspects HTTPS answers with its own.
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(SILENCE))
        .timeout_recv_response(Some(SILENCE))
        .build()
        .into();
    let mut req = agent.get(url).header("user-agent", "quoll");
    if have > 0 {
        req = req.header("range", format!("bytes={have}-"));
    }
    let res = req.call().map_err(|e| Error::Net(e.to_string()))?;
    let goes_on = res.status().as_u16() == 206;
    let body = res.into_body().into_with_config().limit(u64::MAX).reader();
    Ok((Listened::new(body, SILENCE), goes_on))
}

/// A body that ends in an error when nothing comes for a while. A connection that died half way
/// (Wi-Fi gone, the laptop slept) sends no word of it, and reading from it never returns.
struct Listened {
    pieces: Receiver<io::Result<Vec<u8>>>,
    piece: io::Cursor<Vec<u8>>,
    silence: Duration,
}

impl Listened {
    fn new(mut body: impl Read + Send + 'static, silence: Duration) -> Self {
        let (tx, pieces) = sync_channel(4);
        // Left behind when it hangs; it holds nothing but the connection.
        std::thread::spawn(move || {
            loop {
                let mut piece = vec![0; 64 * 1024];
                let read = body.read(&mut piece).map(|n| {
                    piece.truncate(n);
                    piece
                });
                let last = read.as_ref().map_or(true, Vec::is_empty);
                if tx.send(read).is_err() || last {
                    return;
                }
            }
        });
        Self {
            pieces,
            piece: io::Cursor::default(),
            silence,
        }
    }
}

impl Read for Listened {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.piece.read(buf)?;
        if n > 0 {
            return Ok(n);
        }
        let next = self.pieces.recv_timeout(self.silence);
        self.piece = io::Cursor::new(next.map_err(|_| io::ErrorKind::TimedOut)??);
        self.piece.read(buf)
    }
}

fn hash(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut sum = Sha256::new();
    let mut piece = vec![0; 1024 * 1024];
    loop {
        let n = file.read(&mut piece)?;
        if n == 0 {
            break;
        }
        sum.update(&piece[..n]);
    }
    let mut hex = String::new();
    for b in sum.finalize() {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: Source = Source {
        url: "test",
        file: "m.gguf",
        bytes: 5,
        sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
    };

    fn serve(from: &'static [u8]) -> impl Fn(&str, u64) -> Result<(&'static [u8], bool), Error> {
        move |_, have| Ok((&from[usize::try_from(have).unwrap()..], have > 0))
    }

    #[test]
    fn a_download_gets_its_name_only_when_it_is_whole() {
        let dir = tempfile::tempdir().unwrap();
        let cut = |_: &str, _: u64| Ok((&b"hel"[..], false));
        let got = HELLO.fetch_from(dir.path(), &mut |_| true, cut);
        assert!(matches!(got, Err(Error::Net(_))), "{got:?}");
        assert!(HELLO.ready(dir.path()).is_none());

        let mut seen = Vec::new();
        let mut progress = |n| {
            seen.push(n);
            true
        };
        let path = HELLO
            .fetch_from(dir.path(), &mut progress, serve(b"hello"))
            .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"hello");
        assert_eq!(seen, [3, 5], "goes on after the three bytes it had");
        assert_eq!(HELLO.ready(dir.path()), Some(path));
    }

    #[test]
    fn a_server_that_starts_again_is_followed() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("m.gguf.part"), b"xy").unwrap();
        let again = |_: &str, _: u64| Ok((&b"hello"[..], false));
        let path = HELLO.fetch_from(dir.path(), &mut |_| true, again).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"hello");
    }

    #[test]
    fn another_file_is_thrown_away() {
        let dir = tempfile::tempdir().unwrap();
        for other in [&b"HELLO"[..], b"<html>sign in</html>"] {
            let got = HELLO.fetch_from(dir.path(), &mut |_| true, serve(other));
            assert!(matches!(got, Err(Error::Wrong)), "{got:?}");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn the_person_can_stop_it() {
        let dir = tempfile::tempdir().unwrap();
        let got = HELLO.fetch_from(dir.path(), &mut |_| false, serve(b"hello"));
        assert!(matches!(got, Err(Error::Stopped)), "{got:?}");
    }

    /// Gives two bytes, then hangs.
    struct Dies(bool);

    impl Read for Dies {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if std::mem::replace(&mut self.0, true) {
                std::thread::sleep(Duration::from_secs(60));
            }
            buf[..2].copy_from_slice(b"he");
            Ok(2)
        }
    }

    #[test]
    fn a_dead_connection_ends_the_download() {
        let mut body = Listened::new(Dies(false), Duration::from_millis(100));
        let mut got = Vec::new();
        let end = body.read_to_end(&mut got).unwrap_err();
        assert_eq!(
            (got.as_slice(), end.kind()),
            (&b"he"[..], io::ErrorKind::TimedOut)
        );
        let mut whole = Listened::new(&b"hello"[..], Duration::from_secs(5));
        got.clear();
        whole.read_to_end(&mut got).unwrap();
        assert_eq!(got, b"hello");
    }
}

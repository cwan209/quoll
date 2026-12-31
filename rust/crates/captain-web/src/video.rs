//! Which files are videos the system's player shows. An agent names the file, so its bytes decide too:
//! a list of addresses called `demo.mp4` would have the player load them.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;

/// What a video's cover needs to be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    pub png: Vec<u8>,
    /// How long the video is.
    pub seconds: u64,
}

/// Whether the name is a video's. `.webm` is not here: the system's player has no use for it.
#[must_use]
pub fn is_named(file: &Path) -> bool {
    let ending = file.extension().and_then(|e| e.to_str());
    ending.is_some_and(|e| ["mp4", "mov", "m4v"].contains(&e.to_ascii_lowercase().as_str()))
}

/// Whether the file is one, by its name and by how it begins. Reads the disk.
#[must_use]
pub fn is_video(file: &Path) -> bool {
    if !is_named(file) || !file.is_file() {
        return false;
    }
    let mut start = [0; 8];
    let read = File::open(file).and_then(|mut f| f.read_exact(&mut start));
    // The first box of the file; `QuickTime`'s old ones have no `ftyp`.
    read.is_ok()
        && [&b"ftyp"[..], b"moov", b"mdat", b"wide", b"free", b"skip"].contains(&&start[4..])
}

/// `1:05`, or `1:02:03` from an hour on.
#[must_use]
pub fn length(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_is_told_by_its_name_and_its_first_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            is_video(&path)
        };
        assert!(file("a.mp4", b"\0\0\0\x20ftypisom"));
        assert!(file("b.MOV", b"\0\0\0\x08wide\0\0"));
        assert!(!file("list.mp4", b"#EXTM3U\nhttps://a.b/c.ts"));
        assert!(!file("half.mp4", b"\0\0"));
        assert!(!file("notes.txt", b"\0\0\0\x20ftypisom"));
        assert!(!is_video(&dir.path().join("gone.mp4")));
    }

    #[test]
    fn lengths_read_as_a_player_shows_them() {
        assert_eq!([0, 65, 3723].map(length), ["0:00", "1:05", "1:02:03"]);
    }
}

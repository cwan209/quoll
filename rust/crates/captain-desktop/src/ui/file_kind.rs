//! Which program a file is for, by its kind. The person's editor is for code: a video or a drawing
//! has an app of its own (Luke 12/31, when `GoLand` came up for an `.mp4` and a `.drawio`).
//!
//! The paths come from agents and the system's default app of an unknown kind may run the file, so
//! only the kinds listed here go to it.

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

/// Shown as a page or a picture, by the app itself where it can. The browser or Preview runs
/// nothing on this machine.
const PAGES: [&str; 14] = [
    "html", "htm", "svg", "pdf", "png", "jpg", "jpeg", "gif", "webp", "heic", "tif", "tiff", "bmp",
    "icns",
];

/// Pages that are also code: their source may be what is meant.
const SOURCES: [&str; 3] = ["html", "htm", "svg"];

/// For an app of their own: video, sound, drawings, office files without macros. Not `key`: that is
/// a private key as often as a Keynote file.
const DOCUMENTS: [&str; 32] = [
    "mp4",
    "m4v",
    "mov",
    "avi",
    "mkv",
    "webm",
    "mp3",
    "m4a",
    "wav",
    "aac",
    "flac",
    "ogg",
    "aiff",
    "drawio",
    "dio",
    "excalidraw",
    "sketch",
    "fig",
    "vsdx",
    "psd",
    "docx",
    "xlsx",
    "pptx",
    "odt",
    "ods",
    "odp",
    "rtf",
    "pages",
    "numbers",
    "csv",
    "tsv",
    "epub",
];

/// The real file, not the name of a link to it, when its kind is one of `kinds`.
fn real(file: &Path, kinds: &[&str]) -> Option<PathBuf> {
    let real = file.canonicalize().ok()?;
    let kind = real.extension()?.to_str()?.to_ascii_lowercase();
    (kinds.contains(&kind.as_str()) && real.is_file()).then_some(real)
}

/// A page, a PDF or a picture. With `source`, one that is also code is left to the editor.
#[must_use]
pub fn page(file: &Path, source: bool) -> Option<PathBuf> {
    real(file, &PAGES).filter(|f| !source || real(f, &SOURCES).is_none())
}

/// A file with an app of its own. Not one that may be run: with no app for its kind the system
/// could take it for a program.
#[must_use]
pub fn document(file: &Path) -> Option<PathBuf> {
    real(file, &DOCUMENTS).filter(|f| {
        f.metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 == 0)
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn code_is_for_the_editor_and_the_rest_for_its_own_app() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = dir.path().canonicalize().unwrap().join(name);
            std::fs::write(&path, "x").unwrap();
            path
        };
        for name in ["demo.MP4", "flow.drawio", "plan.docx", "costs.csv"] {
            let path = file(name);
            assert_eq!(document(&path), Some(path.clone()), "{name}");
            assert_eq!(page(&path, false), None, "{name}");
        }
        // `flow.drawio.svg` is a picture; TypeScript's `.ts` is no video.
        for name in ["a.pdf", "a.png", "flow.drawio.svg"] {
            assert!(page(&file(name), false).is_some(), "{name}");
        }
        for name in [
            "main.go",
            "app.ts",
            "a.json",
            "server.key",
            "run.command",
            "Makefile",
        ] {
            let path = file(name);
            assert!(
                document(&path).is_none() && page(&path, false).is_none(),
                "{name}"
            );
        }
        assert!(page(&file("a.html"), true).is_none() && page(&file("a.png"), true).is_some());
    }

    #[test]
    fn nothing_that_could_run_goes_to_the_system() {
        let dir = tempfile::tempdir().unwrap();
        let (script, link) = (dir.path().join("run.command"), dir.path().join("a.mp4"));
        std::fs::write(&script, "x").unwrap();
        std::os::unix::fs::symlink(&script, &link).unwrap();
        assert_eq!(document(&link), None);
        let program = dir.path().join("a.drawio");
        std::fs::write(&program, "x").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(document(&program), None);
    }
}

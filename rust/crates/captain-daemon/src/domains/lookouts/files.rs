//! Lookouts that another program wrote down, one YAML file each in `~/.captain/lookouts`. That
//! program needs to know nothing else of Quoll: what became of its file stands beside it, in
//! `<name>.status.txt`.
//!
//! A new file waits, switched off, for the person: nobody has told Quoll to run that script. A change
//! leaves the switch alone: one that went off by itself would be taken for quiet. Who may write the
//! file may write the script too, so asking again would protect nothing.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use captain_core::domains::lookouts::{AddParams, Lookout, SetParams, Source};
use captain_protocol::{CaptainError, ErrorCode};
use serde::{Deserialize, Serialize};
use url::Url;

use super::looking::Looker;
use super::script;

const MOST_BYTES: u64 = 64 * 1024;
const KNOWN: &str = ".known.json";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    name: Option<String>,
    script: Option<String>,
    url: Option<String>,
    every: Option<String>,
    call_when: String,
    repo: Option<String>,
}

/// A file with everything in it checked.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    name: String,
    source: Source,
    every: Option<u32>,
    call_when: String,
    repo: Option<String>,
}

/// What a file said when it was last read, and the lookout that came of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    text: String,
    lookout: Option<String>,
}

#[derive(Debug)]
pub struct Files {
    dir: PathBuf,
    known: BTreeMap<String, Known>,
    /// Gone at the last look: an editor may be replacing them.
    gone: HashSet<String>,
}

fn seconds(every: &str) -> Option<u32> {
    let every = every.trim();
    let (n, unit) = every.split_at(every.find(|c: char| !c.is_ascii_digit())?);
    let unit = match unit.trim() {
        "s" => 1,
        "m" | "min" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => return None,
    };
    let all = n.parse::<u32>().ok()?.checked_mul(unit)?;
    (60..=86_400).contains(&all).then_some(all)
}

fn full(home: Option<&Path>, path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}

/// What the file `stem` wants, or what is wrong with it.
fn read(stem: &str, text: &str, home: Option<&Path>) -> Result<Wanted, String> {
    let w: Written = serde_saphyr::from_str(text).map_err(|e| e.to_string())?;
    let (name, call_when) = (w.name.unwrap_or_else(|| stem.to_owned()), w.call_when);
    let (name, call_when) = (name.trim().to_owned(), call_when.trim().to_owned());
    if name.is_empty() || name.chars().count() > 60 {
        return Err("name: 1 to 60 characters".into());
    }
    if call_when.is_empty() || call_when.chars().count() > 1000 {
        return Err("call_when: 1 to 1000 characters".into());
    }
    let every = match w.every.as_deref().map(|e| (e, seconds(e))) {
        Some((e, None)) => return Err(format!("every: {e} is not between 1m and 1d, such as 10m")),
        Some((_, good)) => good,
        None => None,
    };
    let script = w.script.map(|s| script::checked(home, &s)).transpose();
    let script = script.map_err(|e| format!("script: {}", e.body.message))?;
    if let Some(u) = &w.url
        && !Url::parse(u).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
    {
        return Err(format!("url: {u} is no web address"));
    }
    let repo = w.repo.map(|r| full(home, &r));
    if let Some(r) = repo.as_ref().filter(|r| !r.join(".git").exists()) {
        return Err(format!("repo: {} is no repository", r.display()));
    }
    let source = Source {
        // With a page alone, the page is what is read.
        reported: script.is_none() && w.url.is_none(),
        script,
        url: w.url.unwrap_or_default(),
    };
    Ok(Wanted {
        name,
        source,
        every,
        call_when,
        repo: repo.map(|r| r.to_string_lossy().into_owned()),
    })
}

fn status(l: &Lookout, new: bool) -> String {
    let mut out = format!("OK: {}\n", l.id);
    if new {
        out.push_str("It is switched off until the person turns it on in Quoll.\n");
    }
    if l.reported {
        out.push_str("It has no script: hand in what goes on with\n");
        let _ = writeln!(out, "  capi lookout report {} --text-file -", l.id);
    }
    out
}

impl Files {
    pub fn new(home: &Path) -> Self {
        let dir = home.join("lookouts");
        let known = match fs::read_to_string(dir.join(KNOWN)) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "what came of the lookouts' files is forgotten");
                BTreeMap::new()
            }),
            Err(_) => BTreeMap::new(),
        };
        Self {
            dir,
            known,
            gone: HashSet::new(),
        }
    }

    /// Bring the lookouts in step with the files. What is wrong with one is said beside it.
    pub fn follow(&mut self, looker: &Looker) {
        let there = match self.there() {
            Ok(there) => there,
            // Not "all were deleted".
            Err(e) => {
                tracing::warn!(error = %e, "the lookouts' files");
                return;
            }
        };
        let before = self.known.clone();
        for (file, text) in &there {
            let known = self.known.get(file).cloned().unwrap_or_default();
            if self.known.contains_key(file) && known.text == *text {
                continue;
            }
            let stem = file
                .rsplit_once('.')
                .map_or(file.as_str(), |(stem, _)| stem);
            let home = looker.rt.config.var("HOME").map(Path::new);
            let (lookout, said) = match read(stem, text, home)
                .and_then(|w| keep(looker, &known, &w).map_err(|e| e.body.message))
            {
                Ok((l, new)) => (Some(l.id.clone()), status(&l, new)),
                Err(why) => (known.lookout, format!("NOT USED: {why}\n")),
            };
            let text = text.clone();
            self.known.insert(file.clone(), Known { text, lookout });
            if let Err(e) = fs::write(self.dir.join(format!("{stem}.status.txt")), said) {
                tracing::warn!(error = %e, file, "could not say what became of a lookout's file");
            }
        }
        let missing: HashSet<String> = (self.known.keys())
            .filter(|f| !there.contains_key(*f))
            .cloned()
            .collect();
        for file in missing.intersection(&self.gone) {
            if let Some(known) = self.known.remove(file)
                && let Some(id) = known.lookout
                && let Err(e) = off(looker, &id)
            {
                tracing::warn!(error = %e, id, "a lookout whose file is gone stays on");
            }
        }
        self.gone = missing;
        if self.known != before {
            self.remember();
        }
    }

    fn there(&self) -> std::io::Result<BTreeMap<String, String>> {
        let mut out = BTreeMap::new();
        let entries = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(out),
            entries => entries?,
        };
        for entry in entries {
            let path = entry?.path();
            let yaml = path.extension().is_some_and(|x| x == "yaml" || x == "yml");
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !yaml || name.starts_with('.') || !path.is_file() {
                continue;
            }
            let text = if fs::metadata(&path)?.len() > MOST_BYTES {
                String::new()
            } else {
                String::from_utf8_lossy(&fs::read(&path)?).into_owned()
            };
            out.insert(name.to_owned(), text);
        }
        Ok(out)
    }

    fn remember(&self) {
        let kept = serde_json::to_vec(&self.known)
            .map_err(std::io::Error::from)
            .and_then(|body| {
                let tmp = self.dir.join(".known.tmp");
                fs::write(&tmp, body)?;
                fs::rename(tmp, self.dir.join(KNOWN))
            });
        if let Err(e) = kept {
            tracing::warn!(error = %e, "could not note what came of the lookouts' files");
        }
    }
}

/// The lookout of a file, and whether it is new. One that the person deleted comes back only once its
/// file changes.
fn keep(looker: &Looker, known: &Known, w: &Wanted) -> Result<(Lookout, bool), CaptainError> {
    let before = match known.lookout.as_deref().map(|id| looker.get(id)) {
        Some(Ok(w)) => Some(w.lookout),
        Some(Err(e)) if e.code() != ErrorCode::NotFound => return Err(e),
        _ => None,
    };
    if let Some(before) = before {
        let p = SetParams {
            id: before.id.clone(),
            name: Some(w.name.clone()),
            source: Some(w.source.clone()),
            call_when: Some(w.call_when.clone()),
            repo: w.repo.clone(),
            interval_sec: w.every,
            ..SetParams::default()
        };
        let set = (looker.store).command_as("system", |c, ctx| c.lookout_set(ctx, &p))?;
        looker.was_set(&before, &set.lookout)?;
        return Ok((set.lookout, false));
    }
    let p = AddParams {
        name: w.name.clone(),
        asked: format!("{}: {}", w.name, w.call_when),
        url: w.source.url.clone(),
        script: w.source.script.clone(),
        reported: w.source.reported,
        call_when: w.call_when.clone(),
        then: None,
        repo: w.repo.clone(),
        interval_sec: w.every,
        off: true,
    };
    let made = (looker.store).command_as("system", |c, ctx| c.lookout_add(ctx, &p))?;
    Ok((made.lookout, true))
}

fn off(looker: &Looker, id: &str) -> Result<(), CaptainError> {
    let before = match looker.get(id) {
        Ok(w) => w.lookout,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let p = SetParams {
        id: id.to_owned(),
        on: Some(false),
        ..SetParams::default()
    };
    let set = (looker.store).command_as("system", |c, ctx| c.lookout_set(ctx, &p))?;
    looker.was_set(&before, &set.lookout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_says_what_to_read_how_often_and_when_to_call() {
        let w = read(
            "backups",
            "call_when: >\n  the same one failed\n  twice   # not once\nevery: 10m\n",
            None,
        )
        .unwrap();
        assert_eq!((w.name.as_str(), w.every), ("backups", Some(600)));
        assert!(w.call_when.starts_with("the same one failed twice"));
        assert!(w.source.reported, "no script and no page");
        let page = read("x", "url: https://x.example\ncall_when: down\n", None).unwrap();
        assert!(!page.source.reported);
    }

    #[test]
    fn what_is_wrong_is_named() {
        let wrong = |text: &str| read("x", text, None).unwrap_err();
        assert!(wrong("name: x\n").contains("call_when"));
        assert!(wrong("call_when: a\nevry: 5m\n").contains("evry"));
        for every in ["5", "10 weeks", "30s", "2d", "-5m"] {
            let text = format!("call_when: a\nevery: {every}\n");
            assert!(wrong(&text).contains("every"), "{every}");
        }
        assert!(wrong("call_when: a\nscript: ~/nowhere\n").starts_with("script:"));
        assert!(wrong("call_when: a\nurl: file:///etc/passwd\n").starts_with("url:"));
    }
}

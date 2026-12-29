//! The commands that our own texts tell an agent or the person to run work as they are written. Three
//! left out a required option: every agent's instructions had `task log` without `--kind` (12/29).

use std::fs;
use std::path::{Path, PathBuf};

use captain_protocol::Api;

use crate::args::{extract_globals, parse_params};
use crate::commands::CommandTable;
use crate::invalid::validate_params;

struct NoFiles;
impl crate::args::Files for NoFiles {
    fn read_file(&self, _: &str) -> std::io::Result<String> {
        Ok(String::new())
    }
    fn read_stdin(&self) -> std::io::Result<String> {
        Ok(String::new())
    }
}

fn texts(dir: &Path, found: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.contains("test") {
            continue;
        }
        if path.is_dir() {
            texts(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs" || e == "md") {
            found.push(path);
        }
    }
}

/// `text` with everything between `open` and `close` put as `with`, the innermost first.
fn filled(text: &str, (open, close): (char, char), with: &str) -> String {
    let mut out = text.to_owned();
    loop {
        let inner = out.match_indices(close).find_map(|(end, _)| {
            let start = out[..end].rfind(open)?;
            Some(start..=end)
        });
        let Some(inner) = inner else { return out };
        out.replace_range(inner, with);
    }
}

/// What `command`, as a text has it, lacks.
fn lacks(table: &CommandTable, command: &str) -> Option<String> {
    let mut line = command.replace("\\\"", "\"");
    for (marks, with) in [
        (('"', '"'), "x"),
        (('\'', '\''), "x"),
        (('<', '>'), "1"),
        (('{', '}'), "1"),
    ] {
        line = filled(&line, marks, with);
    }
    let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    let (globals, words) = extract_globals(&words, false).ok()?;
    let hit = table.matches(&words)?;
    // Only its name, or with something left out on purpose.
    if hit.rest.is_empty() || line.contains('…') || line.contains("...") {
        return None;
    }
    let p = match parse_params(hit.command, &hit.rest, &globals, &NoFiles) {
        Ok(p) => p,
        Err(e) if e.body.message.contains("unknown option") => return Some(e.body.message),
        Err(_) => return None,
    };
    let e = validate_params(Api::get().unwrap(), hit.command, &p).err()?;
    let (_, missing) = e.body.message.split_once(" needs ")?;
    // `capi captain say --pr-list`: that it wants the words themselves too, nobody misses.
    let is_told = ["--text", "<text>", "<body>"].contains(&missing);
    (!is_told).then_some(e.body.message)
}

#[test]
fn what_our_texts_say_to_run_has_all_it_needs() {
    let table = CommandTable::build(Api::get().unwrap()).unwrap();
    assert!(lacks(&table, "task log <task> --text \"<line>\"").is_some());
    let mut files = Vec::new();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for e in fs::read_dir(crates).unwrap() {
        let src = e.unwrap().path().join("src");
        if src.is_dir() {
            texts(&src, &mut files);
        }
    }
    let mut seen = 0;
    let mut wrong = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        let ours = text.split("#[cfg(test)]").next().unwrap_or_default();
        let prose: Vec<&str> = ours
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .map(|l| l.trim_end_matches('\\'))
            .collect();
        let prose = prose.join("\n");
        for told in prose.split("`capi ").skip(1) {
            let Some((command, after)) = told.split_once('`') else {
                continue;
            };
            seen += 1;
            // It names the rest behind the command.
            if after.starts_with(" with the same --") {
                continue;
            }
            if let Some(why) = lacks(&table, command) {
                wrong.push(format!("{}: `capi {command}`: {why}", file.display()));
            }
        }
    }
    assert!(seen > 200, "{seen}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

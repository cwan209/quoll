//! The commands run with ▶, shown at their block, and what Quoll is told of them (Luke 12/28: "Run
//! the command inside the conversation and pipe the output to quoll?"). Before, they ran in a pane
//! under the chat, and the person had to write that the push was done.
//!
//! They belong to the app, not to the chat's page: that one goes after eight others, and a push must
//! not end with it. What Quoll was told is in the history, so the output is there after a restart.

use std::collections::{HashMap, HashSet};

use captain_client::CallOptions;
use captain_protocol::ran::Ran;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, EventEmitter, Global, Subscription};
use serde::Deserialize as _;
use serde_json::{Value, json};

use super::chat::{Line, Page, Who};
use super::run_block::{Command, argv};
use crate::app::nav;
use crate::store::model::unix_seconds;
use crate::t;
use crate::term::pane::{Connect, TermPane};
use crate::term::source::Source;

/// The turn of the message a command stands in, and the command.
pub type Key = (String, String);

/// The most Quoll gets of an output: its first lines and, as errors come last, more of its end.
const HEAD: (usize, usize) = (40, 3_000);
const TAIL: (usize, usize) = (160, 9_000);
/// The most of one line, in characters.
const WIDE: usize = 1_000;

/// Whether Quoll knows how a command ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    Telling,
    Yes,
    No,
}

/// One command started from a block.
#[allow(missing_debug_implementations)] // holds entities
pub struct Run {
    /// Its terminal; gone once the person stopped it.
    pub pane: Option<Entity<TermPane>>,
    /// How it ended, as Quoll is told; none while it runs.
    pub ended: Option<(Ran, Told)>,
    ends: Option<Subscription>,
}

/// Something about the command of this key changed what its block shows.
#[derive(Debug, Clone)]
pub enum Changed {
    Looks(Key),
    /// It ended, and Quoll is being told.
    Ended(Key),
}

#[derive(Default)]
#[allow(missing_debug_implementations)] // holds entities
pub struct Runs {
    runs: HashMap<Key, Run>,
    /// The ones whose whole output is on show.
    open: HashSet<Key>,
}

impl EventEmitter<Changed> for Runs {}

struct Kept(Entity<Runs>);

impl Global for Kept {}

/// The app's commands, made on first use.
pub fn runs(cx: &mut App) -> Entity<Runs> {
    if let Some(kept) = cx.try_global::<Kept>() {
        return kept.0.clone();
    }
    let runs = cx.new(|_| Runs::default());
    cx.set_global(Kept(runs.clone()));
    runs
}

impl Runs {
    #[must_use]
    pub fn get(&self, key: &Key) -> Option<&Run> {
        self.runs.get(key)
    }

    #[must_use]
    pub fn is_open(&self, key: &Key) -> bool {
        self.open.contains(key)
    }

    /// How many still run.
    #[must_use]
    pub fn running(&self) -> usize {
        self.runs.values().filter(|r| r.ended.is_none()).count()
    }

    pub fn toggle(&mut self, key: &Key, cx: &mut Context<Self>) {
        if !self.open.remove(key) {
            self.open.insert(key.clone());
        }
        cx.emit(Changed::Looks(key.clone()));
    }

    /// Starts `cmd` in `dir`, unless it runs already. Its pane is for the owner to give the
    /// keyboard to.
    pub fn start(
        &mut self,
        key: Key,
        cmd: &Command,
        dir: &str,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TermPane>> {
        if self.get(&key).is_some_and(|r| r.ended.is_none()) {
            return None;
        }
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
        let argv = argv(cmd, dir, &shell);
        // Without a daemon (tests, whose scheduler refuses a pty's threads) nothing runs.
        let connect: Connect = if nav::store(cx).read(cx).is_live() {
            // Over when the command is, though something it left behind still holds the terminal.
            Box::new(move |cols, rows| Source::shell(&argv, None, cols, rows))
        } else {
            Box::new(|_, _| Ok(Source::fed()))
        };
        let pane = cx.new(|cx| {
            TermPane::new(t!("命令", "Command").into(), connect, cx)
                .in_dir(dir)
                .inside_a_list()
        });
        let of = key.clone();
        let sub = cx.observe(&pane, move |this, pane, cx| {
            let pane = pane.read(cx);
            if pane.ended() {
                let (code, text) = (pane.exit_code(), pane.text());
                this.over(&of, code, &text, cx);
            }
        });
        self.open.remove(&key);
        self.runs.insert(
            key.clone(),
            Run {
                pane: Some(pane.clone()),
                ended: None,
                ends: Some(sub),
            },
        );
        cx.emit(Changed::Looks(key));
        Some(pane)
    }

    /// The person had enough of it. What it printed so far stays, and Quoll hears of it.
    pub fn stop(&mut self, key: &Key, cx: &mut Context<Self>) {
        let running = self.get(key).filter(|r| r.ended.is_none());
        let Some(pane) = running.and_then(|r| r.pane.clone()) else {
            return;
        };
        let text = pane.read(cx).text();
        self.over(key, None, &text, cx);
        if let Some(run) = self.runs.get_mut(key) {
            // Its program ends with it.
            (run.pane, run.ends) = (None, None);
        }
    }

    fn over(&mut self, key: &Key, exit_code: Option<i64>, text: &str, cx: &mut Context<Self>) {
        let Some(run) = self.runs.get_mut(key).filter(|r| r.ended.is_none()) else {
            return;
        };
        let ran = Ran {
            command: key.1.clone(),
            exit_code,
            output: cut(text),
        };
        run.ended = Some((ran, Told::Telling));
        self.tell(key, cx);
        cx.emit(Changed::Ended(key.clone()));
    }

    /// Tells Quoll how it ended, again if that failed.
    pub fn tell(&mut self, key: &Key, cx: &mut Context<Self>) {
        let Some((ran, told)) = self.runs.get_mut(key).and_then(|r| r.ended.as_mut()) else {
            return;
        };
        *told = Told::Telling;
        let mut params = json!({"command": ran.command, "output": ran.output});
        if let Some(code) = ran.exit_code {
            params["exitCode"] = code.into();
        }
        let task =
            nav::store(cx)
                .read(cx)
                .call("captain.ran", &params, &CallOptions::default(), cx);
        let key = key.clone();
        cx.emit(Changed::Looks(key.clone()));
        cx.spawn(async move |this, cx| {
            let told = if task.await.is_ok() {
                Told::Yes
            } else {
                Told::No
            };
            let _ = this.update(cx, |this, cx| {
                if let Some((_, was)) = this.runs.get_mut(&key).and_then(|r| r.ended.as_mut()) {
                    *was = told;
                }
                cx.emit(Changed::Looks(key));
            });
        })
        .detach();
    }
}

/// As many whole lines as fit in `(lines, characters)`.
fn fitting<'a>(lines: impl Iterator<Item = &'a String>, (most, chars): (usize, usize)) -> usize {
    let mut left = chars;
    lines
        .take(most)
        .take_while(|l| {
            let size = l.chars().count() + 1;
            let fits = size <= left;
            left = left.saturating_sub(size);
            fits
        })
        .count()
}

/// What Quoll gets of an output. English, as all it is told.
#[must_use]
pub fn cut(text: &str) -> String {
    let lines: Vec<String> = text
        .trim_end()
        .lines()
        .map(|l| match l.char_indices().nth(WIDE) {
            Some((at, _)) => format!("{}…", &l[..at]),
            None => l.to_owned(),
        })
        .collect();
    let head = fitting(lines.iter(), HEAD);
    let tail = fitting(lines.iter().rev(), TAIL);
    if head + tail >= lines.len() {
        return lines.join("\n");
    }
    let end = lines.len() - tail;
    let gap = format!("[… {} lines left out …]", end - head);
    [&lines[..head], &[gap], &lines[end..]].concat().join("\n")
}

/// The commands Quoll was told of in the history, by the newest of `lines` before that holds each.
#[must_use]
pub fn past(history: &Value, lines: &[&Line]) -> HashMap<Key, Ran> {
    let Ok(page) = Page::deserialize(history) else {
        return HashMap::new();
    };
    let mut past = HashMap::new();
    for i in page.items {
        if i.origin != "system" || i.kind != "user_text" {
            continue;
        }
        let Some(ran) = Ran::read(&i.body) else {
            continue;
        };
        let at = unix_seconds(&i.created_at);
        let holds = |l: &&&Line| {
            l.who == Who::Captain && (at.is_none() || l.at <= at) && holds(&l.text, &ran.command)
        };
        if let Some(line) = lines.iter().rev().find(holds) {
            past.insert((line.turn.clone(), ran.command.clone()), ran);
        }
    }
    past
}

/// Whether `command` is a block of `text`, which may be indented in a list or have `$ ` prompts.
fn holds(text: &str, command: &str) -> bool {
    let bare = |l: &str| {
        let l = l.trim();
        l.strip_prefix("$ ").unwrap_or(l).to_owned()
    };
    let has: HashSet<String> = text.lines().map(bare).collect();
    command.lines().all(|l| has.contains(&bare(l)))
}

/// The lines of an ended command's output that show unasked.
const SHOWN: usize = 6;

/// What shows of the output until the person asks for all of it: its end, where the result is. Of a
/// failed one, from the first line that says what failed: npm's advertisement for its next version
/// stood at the end of a failed test run and hid which test it was (Mac mini 12/29).
#[must_use]
pub fn gist(ran: &Ran) -> Vec<&str> {
    let lines: Vec<&str> = ran.output.lines().collect();
    let end = lines.len().saturating_sub(SHOWN);
    let failed = ran.exit_code.is_some_and(|c| c != 0);
    let from = failed
        .then(|| lines.iter().position(|l| says_a_failure(l)))
        .flatten()
        .map_or(end, |at| at.min(end));
    lines[from..].iter().take(SHOWN).copied().collect()
}

fn says_a_failure(line: &str) -> bool {
    let line = line.trim_start().to_lowercase();
    // A test that passed may be about failing, and a summary may count none.
    let passed = ["ok ", "✓", "✔", "√", "pass"];
    let none = ["0 fail", "0 error", "fail 0", "failures: 0", "errors: 0"];
    let says = [
        "not ok", "✗", "✖", "✕", "fail", "error", "fatal", "panicked", "denied", "rejected",
    ];
    !passed.iter().any(|p| line.starts_with(p))
        && !line.ends_with("... ok")
        && !none.iter().any(|n| line.contains(n))
        && says.iter().any(|s| line.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::captain::chat::lines;

    #[test]
    fn a_long_output_keeps_its_start_and_more_of_its_end() {
        assert_eq!(cut("a\nb\n\n"), "a\nb");
        let all: Vec<String> = (0..1000).map(|i| i.to_string()).collect();
        let short = cut(&all.join("\n"));
        assert!(
            short.starts_with("0\n1\n") && short.ends_with("\n999"),
            "{short}"
        );
        assert!(short.contains("\n39\n[… 800 lines left out …]\n840\n"));
        // One line without an end, and many wide ones, stay under what the daemon takes.
        assert_eq!(cut(&"字".repeat(5000)).chars().count(), WIDE + 1);
        let wide = vec!["x".repeat(900); 500].join("\n");
        assert!(cut(&wide).len() < 13_000);
    }

    #[test]
    fn an_output_from_the_history_goes_to_the_newest_message_with_its_command() {
        let row = |turn: &str, origin: &str, kind: &str, body: &str, min: u8| {
            json!({"id": turn, "turnId": turn, "origin": origin, "kind": kind, "body": body,
                "createdAt": format!("2026-12-28T22:{min:02}:00Z")})
        };
        let told = |out: &str| {
            Ran {
                command: "cd /r &&\ngit push".into(),
                exit_code: Some(0),
                output: out.into(),
            }
            .message()
        };
        let block = "1. Push:\n   ```bash\n   cd /r &&\n   git push\n   ```";
        let history = json!({"items": [
            row("t1", "user", "assistant_text", block, 1),
            row("t2", "system", "user_text", &told("one"), 2),
            row("t3", "user", "assistant_text", block, 3),
            row("t4", "system", "user_text", &told("two"), 4),
            // The person may paste one: their words are theirs.
            row("t5", "user", "user_text", &told("three"), 5),
            row("t6", "user", "assistant_text", block, 6),
        ]});
        let lines = lines(&history);
        let past = past(&history, &lines.iter().collect::<Vec<_>>());
        let mut got: Vec<_> = past
            .iter()
            .map(|((t, _), r)| (t.as_str(), r.output.as_str()))
            .collect();
        got.sort_unstable();
        assert_eq!(got, [("t1", "one"), ("t3", "two")]);
    }

    fn shown(code: i64, output: &str) -> String {
        let ran = Ran {
            command: String::new(),
            exit_code: Some(code),
            output: output.into(),
        };
        gist(&ran).join("\n")
    }

    #[test]
    fn a_failed_run_shows_what_failed_and_not_what_npm_adds() {
        let notice = "npm notice\nnpm notice New major version of npm available!\n".repeat(4);
        let out = format!(
            "> test\n\u{2714} an error is shown\ntest a::fails ... ok\n# fail 0\nnot ok 3 - keeps the first row\n  expected 4\n  actual 3\n{notice}"
        );
        let text = shown(1, &out);
        assert!(
            text.starts_with("not ok 3 - keeps the first row\n  expected 4"),
            "{text}"
        );
        assert_eq!(text.lines().count(), 6);
        // It succeeded: the end, whatever the words.
        assert!(shown(0, &out).starts_with("npm notice"));
    }

    #[test]
    fn a_failure_that_names_nothing_shows_its_end() {
        let out = (1..=9)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(shown(2, &out), "4\n5\n6\n7\n8\n9");
        assert_eq!(
            shown(2, &format!("{out}\nerror: x")),
            "5\n6\n7\n8\n9\nerror: x"
        );
        assert_eq!(shown(2, ""), "");
    }
}

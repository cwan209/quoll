//! What a shell makes of a command line: the programs it starts, each with its words. Cut at spaces
//! alone, `git -C "/My Repos/app" push`, `GIT_SSH_COMMAND="ssh -i k" git push` and
//! `url=$(gh pr create)` were no push and no pull request to the hook.
//!
//! It reads what an agent writes in good faith. Who wants to hide a command can.

use std::iter::Peekable;
use std::str::Chars;

const SHELLS: &[&str] = &["sh", "bash", "zsh"];
/// Words that stand before the program they run.
const BEFORE: &[&str] = &[
    "!",
    "builtin",
    "caffeinate",
    "command",
    "do",
    "elif",
    "else",
    "env",
    "exec",
    "gtimeout",
    "if",
    "nice",
    "nohup",
    "setsid",
    "stdbuf",
    "then",
    "time",
    "timeout",
    "until",
    "while",
    "xargs",
    "{",
];
/// Their options that take the next word.
const TAKES_WORD: &[&str] = &["-u", "-s", "-a", "-C", "-c"];

/// One program (its name without the directory) and its arguments, without quotes, redirections,
/// the variables set for it and the programs that only run it (`timeout 60`).
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Call {
    pub words: Vec<String>,
    /// It runs inside another command: `$(…)`, backticks, `<(…)`.
    pub inside: bool,
}

/// Every command of `text`; those inside others, and what `eval` or `sh -c` runs, too.
pub(super) fn calls(text: &str) -> Vec<Call> {
    let mut read = Reader::default();
    read.list(&mut text.chars().peekable(), false);
    let mut found = read.calls;
    let scripts: Vec<String> = found.iter().filter_map(|c| script(&c.words)).collect();
    for s in scripts {
        found.extend(calls(&s));
    }
    found
}

fn script(words: &[String]) -> Option<String> {
    let (name, args) = words.split_first()?;
    if name == "eval" {
        return Some(args.join(" "));
    }
    if !SHELLS.contains(&name.as_str()) {
        return None;
    }
    let runs = |w: &String| w.starts_with('-') && !w.starts_with("--") && w.contains('c');
    let at = args.iter().position(runs)?;
    args.iter()
        .skip(at + 1)
        .find(|w| !w.starts_with('-'))
        .cloned()
}

/// The program that `words` run in the end, and its arguments.
pub(super) fn program(words: &[String]) -> Vec<String> {
    let mut words = words.iter().peekable();
    let mut wrapped = false;
    while let Some(word) = words.peek() {
        let before = BEFORE.contains(&file_name(word));
        let option =
            wrapped && word.starts_with(|c: char| c == '-' || c == '{' || c.is_ascii_digit());
        if !(before || option || word.is_empty() || is_assignment(word)) {
            break;
        }
        wrapped |= before;
        let takes = option && TAKES_WORD.contains(&word.as_str());
        words.next();
        if takes {
            words.next();
        }
    }
    let name = words.next().map(|w| file_name(w).to_owned());
    name.into_iter().chain(words.cloned()).collect()
}

fn file_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The command being read.
#[derive(Default)]
struct Line {
    words: Vec<String>,
    word: Option<String>,
    /// The next word is a file, not an argument.
    to_file: bool,
}

impl Line {
    fn push(&mut self, c: char) {
        self.word.get_or_insert_default().push(c);
    }

    fn end_word(&mut self) {
        if let Some(word) = self.word.take()
            && !std::mem::take(&mut self.to_file)
        {
            self.words.push(word);
        }
    }
}

#[derive(Default)]
struct Reader {
    calls: Vec<Call>,
    inside: bool,
    /// Texts that begin on the next line (`<<EOF`), by the word that ends them.
    texts: Vec<String>,
}

type Text<'a> = Peekable<Chars<'a>>;

impl Reader {
    fn end(&mut self, line: &mut Line) {
        line.end_word();
        line.to_file = false;
        let words = program(&std::mem::take(&mut line.words));
        if !words.is_empty() {
            self.calls.push(Call {
                words,
                inside: self.inside,
            });
        }
    }

    /// Reads commands up to the end, or to the `)` that closes a `$(`.
    fn list(&mut self, text: &mut Text<'_>, closes: bool) {
        let mut line = Line::default();
        let mut open = 0_usize;
        let mut first = self.calls.len();
        while let Some(c) = text.next() {
            match c {
                '\\' => match text.next() {
                    None | Some('\n') => {}
                    Some(plain) => line.push(plain),
                },
                '\'' => {
                    line.word.get_or_insert_default();
                    text.by_ref()
                        .take_while(|c| *c != '\'')
                        .for_each(|c| line.push(c));
                }
                '"' => self.double_quotes(text, &mut line),
                '$' | '`' => self.dollar(c, text, &mut line),
                '#' if line.word.is_none() => while text.next_if(|c| *c != '\n').is_some() {},
                '\n' => {
                    self.end(&mut line);
                    self.here_texts(text, first);
                    first = self.calls.len();
                }
                ')' if closes && open == 0 => break,
                '(' | ')' => {
                    open = if c == '(' {
                        open + 1
                    } else {
                        open.saturating_sub(1)
                    };
                    self.end(&mut line);
                }
                '&' if text.peek() == Some(&'>') => line.end_word(),
                ';' | '|' | '&' => self.end(&mut line),
                '<' | '>' => self.redirection(c, text, &mut line),
                _ if c.is_whitespace() => line.end_word(),
                _ => line.push(c),
            }
        }
        self.end(&mut line);
    }

    fn within(&mut self, read: impl FnOnce(&mut Self)) {
        let before = std::mem::replace(&mut self.inside, true);
        read(self);
        self.inside = before;
    }

    fn double_quotes(&mut self, text: &mut Text<'_>, line: &mut Line) {
        line.word.get_or_insert_default();
        while let Some(c) = text.next() {
            match c {
                '"' => return,
                '\\' => match text.next() {
                    None | Some('\n') => {}
                    Some(plain @ ('"' | '\\' | '$' | '`')) => line.push(plain),
                    Some(other) => {
                        line.push('\\');
                        line.push(other);
                    }
                },
                '$' | '`' => self.dollar(c, text, line),
                _ => line.push(c),
            }
        }
    }

    /// `$(…)` and backticks run what is in them; any other `$` stays in the word.
    fn dollar(&mut self, c: char, text: &mut Text<'_>, line: &mut Line) {
        line.push(c);
        if c == '`' {
            let mut inner = String::new();
            while let Some(c) = text.next() {
                match c {
                    '`' => break,
                    '\\' => inner.extend(text.next()),
                    _ => inner.push(c),
                }
            }
            self.within(|r| r.list(&mut inner.chars().peekable(), false));
        } else if text.next_if_eq(&'(').is_some() {
            self.within(|r| r.list(text, true));
        }
    }

    fn redirection(&mut self, c: char, text: &mut Text<'_>, line: &mut Line) {
        // `2>file`: the number belongs to it.
        if line
            .word
            .as_ref()
            .is_some_and(|w| w.chars().all(|c| c.is_ascii_digit()))
        {
            line.word = None;
        }
        line.end_word();
        if text.next_if_eq(&'(').is_some() {
            line.push(c);
            return self.within(|r| r.list(text, true));
        }
        if c == '<' && text.next_if_eq(&'<').is_some() && text.next_if_eq(&'<').is_none() {
            return self.here(text);
        }
        while text.next_if(|c| matches!(c, '>' | '|' | '&')).is_some() {}
        line.to_file = true;
    }

    fn here(&mut self, text: &mut Text<'_>) {
        text.next_if_eq(&'-');
        while text.next_if(|c| matches!(c, ' ' | '\t')).is_some() {}
        let mut end = String::new();
        while let Some(c) = text.next_if(|c| !c.is_whitespace() && !";|&()<>".contains(*c)) {
            if !matches!(c, '\'' | '"' | '\\') {
                end.push(c);
            }
        }
        self.texts.push(end);
    }

    /// A text is what a program reads, not commands, unless that program is a shell. Without its
    /// end word it is none: `$((1<<2))`.
    fn here_texts(&mut self, text: &mut Text<'_>, first: usize) {
        let runs = self.calls.iter().skip(first).any(|c| {
            c.words.split_first().is_some_and(|(p, args)| {
                SHELLS.contains(&p.as_str()) && args.iter().all(|w| w.starts_with('-'))
            })
        });
        for end in std::mem::take(&mut self.texts) {
            let mut after = text.clone();
            let mut body = String::new();
            while after.peek().is_some() {
                let line: String = after.by_ref().take_while(|c| *c != '\n').collect();
                if line.trim() == end {
                    *text = after;
                    if runs {
                        self.list(&mut body.chars().peekable(), false);
                    }
                    break;
                }
                body.push_str(&line);
                body.push('\n');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<String> {
        calls(text)
            .iter()
            .map(|c| c.words.join("|") + if c.inside { " (inside)" } else { "" })
            .collect()
    }

    #[test]
    fn words_are_what_the_shell_makes_of_them() {
        for (text, want) in [
            (
                "git -C \"/My Repos/app\" push",
                vec!["git|-C|/My Repos/app|push"],
            ),
            ("A='x y' git \\\n  push origin", vec!["git|push|origin"]),
            (
                "a 2>&1 >/dev/null | b &>f; c&&d &",
                vec!["a", "b", "c", "d"],
            ),
            ("ls # git push\n(cd x; ls)", vec!["ls", "cd|x", "ls"]),
            ("echo \"a \\\"b\\\" \\n\" ''", vec!["echo|a \"b\" \\n|"]),
            ("echo 'a; b' \"c | d\"", vec!["echo|a; b|c | d"]),
        ] {
            assert_eq!(read(text), want, "{text}");
        }
    }

    #[test]
    fn a_command_inside_another_is_one_too() {
        for (text, want) in [
            (
                "u=$(gh pr create); echo $u",
                vec!["gh|pr|create (inside)", "echo|$u"],
            ),
            (
                "echo \"at $(date) `pwd`\"",
                vec!["date (inside)", "pwd (inside)", "echo|at $ `"],
            ),
            ("diff <(a b) c", vec!["a|b (inside)", "diff|<|c"]),
            (
                "x $(a $(b) (c)) y",
                vec!["b (inside)", "a|$ (inside)", "c (inside)", "x|$|y"],
            ),
        ] {
            assert_eq!(read(text), want, "{text}");
        }
    }

    #[test]
    fn a_text_is_no_command_but_a_shell_runs_it() {
        assert_eq!(read("cat > a <<'EOF'\ngit push\nEOF\nls"), ["cat", "ls"]);
        assert_eq!(
            read("bash -e <<-EOF\n\tgit push\n\tEOF\nls"),
            ["bash|-e", "git|push", "ls"]
        );
        assert_eq!(read("echo $((1<<2))\nls"), ["echo|$", "ls"]);
    }

    #[test]
    fn what_only_runs_a_program_is_left_out() {
        for (text, want) in [
            ("sudo ls", vec!["sudo|ls"]),
            (
                "env -u A B=1 /usr/bin/timeout -k 5 60s git push",
                vec!["git|push"],
            ),
            ("ls | xargs -I {} rm {}", vec!["ls", "rm|{}"]),
            (
                "bash -euo pipefail -c 'cd \"/a b\"; ls'",
                vec!["bash|-euo|pipefail|-c|cd \"/a b\"; ls", "cd|/a b", "ls"],
            ),
            ("eval 'git push'", vec!["eval|git push", "git|push"]),
            ("f() { git push; }", vec!["f", "git|push", "}"]),
        ] {
            assert_eq!(read(text), want, "{text}");
        }
    }
}

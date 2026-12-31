//! An agent's question, taken apart so that it reads at a glance (Luke 12/23: "poorly formatted"):
//! what it asks, the answers to choose from, and in quieter text what it rests on. Agents write
//! answers into the text, `(A) … (B) …`, when they are too long for `ask.create`'s options; the card
//! then cut the text inside the first one and had no button for any.
//!
//! Only what is surely a list of answers becomes buttons: at least two in order from A or 1, right
//! after a question. Anything else stays text.

use super::pr_names::unseen;
use super::quiet::{columns, plain};
use super::verdict::clip;
use crate::tf;
use crate::ui::language::plural;

/// An answer: its letter or number, and its words.
pub type Choice = (char, String);

/// What stands before and after the question, folded, takes at most this many columns each.
const QUIET: usize = 220;
/// Up to this much more is shown as well: most folded cards hid only a line or two, often the
/// condition one says yes to, such as "if there is a conflict, I resolve it" (real Claude, 12/30).
const LITTLE: usize = 110;
/// More than these are no answers to pick from.
const MOST: usize = 6;
/// A quote is what the person decides about: only one that would push the answers out of sight is
/// cut, a script of twenty lines for one (real Claude, 12/30). In lines of the narrowest card.
const QUOTE: usize = 10;
const LINE: usize = 45;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asked {
    pub question: String,
    /// What the question rests on.
    pub context: String,
    /// What was said after the question with a quote in it, such as words to be posted in the
    /// person's name: they stand above the buttons. One could agree to them unseen, below (real
    /// Claude, 12/25).
    pub quoted: String,
    /// The answers in the text, with their letter or number.
    pub choices: Vec<Choice>,
    /// What was said after the question or the answers.
    pub notes: String,
}

impl Asked {
    /// The context and the notes, cut short; the flag says whether anything was.
    #[must_use]
    pub fn folded(&self) -> (String, String, bool) {
        let cut = |text: &str| {
            // Every PR of a list shows before the person says yes to them.
            let (hidden, links) = unseen(text);
            let max = hidden + if links > 1 { 2 * QUIET } else { QUIET };
            if columns(text) <= max + LITTLE {
                return (text.to_owned(), false);
            }
            clip(text, max)
        };
        let ((context, a), (notes, b)) = (cut(&self.context), cut(&self.notes));
        (context, notes, a || b || self.quote().1)
    }

    /// The quote as it stands on a folded card, and whether it was cut. A cut one says how much
    /// more there is: nobody should agree to a script and take its start for all of it.
    #[must_use]
    pub fn quote(&self) -> (String, bool) {
        // The box around code is as high as another line.
        let tall = |l: &str| columns(&plain(l)).div_ceil(LINE).max(1) + usize::from(is_fence(l));
        let mut room = QUOTE;
        if self.quoted.lines().map(tall).sum::<usize>() <= room {
            return (self.quoted.clone(), false);
        }
        // Two lines for the note at its end.
        room -= 2;
        let mut lines = self.quoted.lines();
        let mut shown = Vec::new();
        while room > 0 {
            let Some(line) = lines.next() else { break };
            shown.push(clip(line, room * LINE).0);
            room = room.saturating_sub(tall(line));
        }
        let fences = shown.iter().filter(|l| is_fence(l)).count();
        if fences % 2 == 1 {
            shown.push("```".to_owned());
        }
        let more = lines
            .filter(|l| !is_fence(l) && !plain(l).trim().is_empty())
            .count();
        if more > 0 {
            let lines = plural(more == 1, "line", "lines");
            let note = tf!("… 还有 {more} 行没显示", "… {more} more {lines} not shown");
            let quote = shown.last().is_some_and(|l| is_quote(l));
            shown.push(if quote {
                format!(">\n> **{note}**")
            } else {
                format!("\n**{note}**")
            });
        }
        (shown.join("\n"), true)
    }
}

/// `None` for a text without a question: it stays as written.
#[must_use]
pub fn read(text: &str) -> Option<Asked> {
    if text.contains("```") {
        return with_code(text);
    }
    let text = &quotes_marked(text);
    let (lead, choices, notes) = split(text).unwrap_or((text, Vec::new(), String::new()));
    let (at, end) = question(lead).or_else(|| {
        // `Pick one:` and its answers.
        (!choices.is_empty()).then(|| (sentences(lead).last().map_or(0, |s| s.0), lead.len()))
    })?;
    let question = lead[at..end].trim();
    // Cutting inside a pair of marks would leave both halves odd.
    if ["**", "`"]
        .iter()
        .any(|m| question.matches(m).count() % 2 == 1)
    {
        return None;
    }
    let after = lead[end..].trim();
    let has_quote = after.lines().any(is_quote);
    let (quoted, after) = if has_quote { (after, "") } else { ("", after) };
    let mut said = vec![after, notes.trim()];
    said.retain(|s| !s.is_empty());
    Some(Asked {
        question: question.to_owned(),
        context: lead[..at].trim().to_owned(),
        quoted: quoted.to_owned(),
        choices,
        notes: said.join("\n\n"),
    })
}

/// A question about code: the code goes under it as a quote does. The last question counts, before
/// the code or after it. Without this the answers of a long one stood out of sight, and an empty box
/// of code above them (12/30).
fn with_code(text: &str) -> Option<Asked> {
    let mut at = 0;
    let mut fences = Vec::new();
    for l in text.split_inclusive('\n') {
        if is_fence(l) {
            fences.push((at, at + l.len()));
        }
        at += l.len();
    }
    let (Some(first), Some(last), 0) = (fences.first(), fences.last(), fences.len() % 2) else {
        return None;
    };
    let after = text[last.1..].trim();
    if let Some(mut asked) = read(after) {
        let quoted = [text[..last.1].trim(), &asked.quoted];
        quoted.join("\n\n").trim().clone_into(&mut asked.quoted);
        return Some(asked);
    }
    let mut asked = read(text[..first.0].trim())?;
    let quoted = [&asked.notes, &asked.quoted, text[first.0..].trim()];
    quoted.join("\n\n").trim().clone_into(&mut asked.quoted);
    asked.notes.clear();
    Some(asked)
}

/// `text` with every passage of its own lines that stands in quotation marks as a Markdown quote.
/// Quoll writes the words to be posted that way too: a question in them became the card's title,
/// and the words stood below the buttons, cut (real Claude, 12/25).
fn quotes_marked(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        let Some((end, words)) = passage(&lines[at..]) else {
            out.push((*line).to_owned());
            at += 1;
            continue;
        };
        out.extend(words.lines().map(|l| format!("> {l}")));
        // Without a blank line Markdown takes the next line into the quote.
        if lines.get(at + end).is_some_and(|l| !l.trim().is_empty()) {
            out.push(String::new());
        }
        at += end;
    }
    out.join("\n")
}

/// The words in quotation marks that `lines` begin with, if a line ends with them, and how many
/// lines those are. `"yes" or "no"` is no such passage.
fn passage(lines: &[&str]) -> Option<(usize, String)> {
    let first = lines.first()?.trim_start();
    let (open, close) = [('"', '"'), ('“', '”'), ('「', '」')]
        .into_iter()
        .find(|(open, _)| first.starts_with(*open))?;
    // A mark alone on its line closes something, such as a script handed to `node -e "`: the lines up
    // to the next mark became a quote, and the whole card with it (real Claude, 12/30).
    let start = first.strip_prefix(open).filter(|s| !s.trim().is_empty())?;
    for n in 1..=lines.len() {
        let rest = lines.get(1..n)?;
        let all = [&[start], rest].concat().join("\n");
        let Some(words) = all.trim_end().strip_suffix(close) else {
            continue;
        };
        // A mark inside that opens nothing has closed the passage before its end.
        let closed_before = words.match_indices(close).any(|(i, _)| {
            let before = &words[..i];
            let (opened, closed) = (before.matches(open).count(), before.matches(close).count());
            if open == close {
                closed % 2 == 0 && !before.ends_with([' ', '\n', '('])
            } else {
                opened <= closed
            }
        });
        return (!closed_before && !words.trim().is_empty()).then(|| (n, words.to_owned()));
    }
    None
}

fn is_quote(line: &str) -> bool {
    line.trim_start().starts_with('>')
}

fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

/// Where the last question stands, with those right before it. One in a quote is somebody else's.
fn question(text: &str) -> Option<(usize, usize)> {
    let own: String = text
        .split_inclusive('\n')
        .map(|l| {
            if is_quote(l) {
                let words = l.trim_end_matches('\n');
                format!("{}{}", " ".repeat(words.len()), &l[words.len()..])
            } else {
                l.to_owned()
            }
        })
        .collect();
    let all = sentences(&own);
    let asks = |s: &(usize, usize)| {
        let s = text[s.0..s.1].trim_end_matches(['*', '`', ')', '"', ' ', '\n']);
        s.ends_with(['?', '？'])
    };
    let last = all.iter().rposition(asks)?;
    let first = all[..last]
        .iter()
        .rposition(|s| !asks(s))
        .map_or(0, |at| at + 1);
    Some((all[first].0, all[last].1))
}

/// The sentences of `text` as ranges; a line break ends one. A full stop counts only before a space
/// and something that can start a sentence, so `e.g. x`, `v1.2` and `main.rs` stay whole.
fn sentences(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut push = |from: usize, to: usize| {
        let s = &text[from..to];
        if !s.trim().is_empty() {
            out.push((from + s.len() - s.trim_start().len(), to));
        }
    };
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        let mut rest = text[end..].chars();
        let stop = match c {
            '\n' | '。' | '！' | '？' => true, // lang: as-is
            '.' | '!' | '?' => {
                rest.next() == Some(' ') && rest.next().is_some_and(|n| !n.is_lowercase())
            }
            _ => false,
        };
        if stop && end > start {
            // The stars that close `**Which one?**` are the sentence's: without them the pair was
            // broken, and the question stayed in the text.
            let bold = text[start..end].matches("**").count() % 2 == 1;
            let end = end
                + if bold && text[end..].starts_with("**") {
                    2
                } else {
                    0
                };
            push(start, end);
            start = end;
        }
    }
    push(start, text.len());
    out
}

/// A mark such as `(A)`, or `1.` at the start of a line: where it starts, where its text starts.
struct Mark {
    at: usize,
    text: usize,
    sign: char,
}

fn marks(text: &str) -> Vec<Mark> {
    let mut out = Vec::new();
    let mut line = 0;
    for l in text.split_inclusive('\n') {
        let start = opening(l);
        if let Some(m) = start {
            out.push(Mark {
                at: line,
                text: line + m.1,
                sign: m.0,
            });
        }
        let from = start.map_or(0, |m| m.1);
        for (i, _) in l[from..].char_indices() {
            let i = from + i;
            let apart = l[..i].chars().next_back().is_none_or(|c| {
                c.is_whitespace() || "*:：;；,，。？、".contains(c) // lang: as-is
            });
            if let Some((sign, len)) = bracketed(&l[i..]).filter(|_| apart) {
                out.push(Mark {
                    at: line + i,
                    text: line + i + len,
                    sign,
                });
            }
        }
        line += l.len();
    }
    out
}

/// `(A)` at the start of `s`, and how long it is.
fn bracketed(s: &str) -> Option<(char, usize)> {
    let inner = s.strip_prefix(['(', '（'])?; // lang: as-is
    let sign = inner.chars().next().filter(char::is_ascii_alphanumeric)?;
    let rest = inner[1..].strip_prefix([')', '）'])?; // lang: as-is
    Some((sign, s.len() - rest.len()))
}

/// `A)`, `- **A.** `, `Option A:` or `1、` at the start of line `l`, and where its text starts.
fn opening(l: &str) -> Option<(char, usize)> {
    let mut s = l.trim_start();
    let zh = ["选项", "方案"]; // lang: as-is
    for lead in ["- ", "* ", "• ", "**", "Option "].into_iter().chain(zh) {
        s = s.strip_prefix(lead).map_or(s, str::trim_start);
    }
    if let Some((sign, len)) = bracketed(s) {
        return Some((sign, l.len() - s.len() + len));
    }
    let sign = s.chars().next().filter(char::is_ascii_alphanumeric)?;
    let s = s[1..].trim_start_matches('*');
    let rest = s.strip_prefix([')', '.', ':', '、', '：', '）'])?; // lang: as-is
    let wide = !s.starts_with([')', '.', ':']);
    (wide || rest.starts_with([' ', '*'])).then_some((sign, l.len() - rest.len()))
}

/// The text before the answers, the answers, and what comes after them.
fn split(text: &str) -> Option<(&str, Vec<Choice>, String)> {
    let marks = marks(text);
    let list = ['A', 'a', '1'].into_iter().find_map(|first| {
        let mut want = u32::from(first);
        let mut list = Vec::new();
        for m in &marks {
            if u32::from(m.sign) == want {
                list.push(m);
                want += 1;
            }
        }
        let lead = &text[..list.first()?.at];
        ((2..=MOST).contains(&list.len()) && leads(lead)).then_some(list)
    })?;
    let mut choices = Vec::new();
    let mut notes = String::new();
    for (i, m) in list.iter().enumerate() {
        let said = if let Some(next) = list.get(i + 1) {
            &text[m.text..next.at]
        } else {
            let (words, rest) = text[m.text..].split_at(end(&text[m.text..], alone(text, m)));
            rest.trim().clone_into(&mut notes);
            words
        };
        let said = tidy(said);
        if said.is_empty() {
            return None;
        }
        choices.push((m.sign, said));
    }
    Some((&text[..list[0].at], choices, notes))
}

/// Mark `m` is the first thing on its line.
fn alone(text: &str, m: &Mark) -> bool {
    text[..m.at].is_empty() || text[..m.at].ends_with('\n')
}

/// Where the last answer ends: with its line and those set in under it, or in running text with its
/// sentence.
fn end(text: &str, own_line: bool) -> usize {
    if !own_line {
        return sentences(text).first().map_or(text.len(), |s| s.1);
    }
    let mut end = 0;
    for l in text.split_inclusive('\n') {
        let set_in = l.starts_with([' ', '\t']) && !l.trim().is_empty();
        if end > 0 && !set_in {
            break;
        }
        end += l.len();
    }
    end
}

/// `lead` asks for one of what follows. A colon alone also comes before a list of facts.
fn leads(lead: &str) -> bool {
    const CHOOSE: [&str; 8] = [
        "which", "choose", "pick", "option", "prefer", "should", "want", "decide",
    ];
    const ZH: [&str; 5] = ["选", "哪", "方案", "还是", "决定"]; // lang: as-is
    let lead = lead.trim_end_matches(|c: char| c.is_whitespace() || c == '*');
    if lead.ends_with(['?', '？']) {
        return true;
    }
    let last = sentences(lead).last().map_or("", |s| &lead[s.0..s.1]);
    let last = last.to_lowercase();
    lead.ends_with([':', '：']) && CHOOSE.iter().chain(&ZH).any(|w| last.contains(w))
}

/// An answer as a button says it: one line, no marks, nothing that only joined it to the next.
fn tidy(said: &str) -> String {
    let said = said.replace("**", "").replace('`', "");
    let words: Vec<&str> = said.split_whitespace().collect();
    let said = words.join(" ");
    let ends = |s: &str| {
        s.trim_end_matches([' ', ',', ';', '，', '；', '、', '?', '？', '.', '。']) // lang: as-is
            .to_owned()
    };
    let said = ends(&said);
    let joined = [" or", " and", " 或", " 或者", " 还是"] // lang: as-is
        .iter()
        .find_map(|w| said.strip_suffix(w));
    joined.map_or_else(|| said.clone(), ends)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<(char, String)> {
        read(text).unwrap_or_default().choices
    }

    fn of(all: &[(char, &str)]) -> Vec<(char, String)> {
        all.iter().map(|(c, s)| (*c, (*s).to_owned())).collect()
    }

    #[test]
    fn a_question_in_bold_is_one() {
        let asked =
            read("Two tests fail.\n\n**Change `a.md`, or the tests?**\nBoth work.").unwrap();
        assert_eq!(asked.question, "**Change `a.md`, or the tests?**");
        assert_eq!(asked.notes, "Both work.");
        let asked = read("**两个测试没过。** 改哪边？**我建议改文档。**").unwrap(); // lang: as-is
        assert_eq!(asked.question, "改哪边？"); // lang: as-is
    }

    #[test]
    fn a_line_or_two_more_is_not_folded_away() {
        let folded = |rest: usize| {
            let (long, more) = ("写".repeat(105), "解".repeat(rest)); // lang: as-is
            let asked = read(&format!("合并 #7 吗？\n{long}。{more}。")).unwrap(); // lang: as-is
            let (_, notes, cut) = asked.folded();
            assert_eq!(notes.ends_with('…'), cut);
            cut
        };
        assert!(!folded(40));
        assert!(folded(80));
    }

    #[test]
    fn answers_in_running_text_are_taken_out_with_what_follows() {
        let a = read("The import needs dates, but `orders.csv` has none in 40 rows. Which way do you want? (A) Skip those rows, (B) use the file's own date; or (C) stop the import.\nNote: the old file is kept.").unwrap_or_default();
        assert_eq!(a.question, "Which way do you want?");
        assert_eq!(
            a.context,
            "The import needs dates, but `orders.csv` has none in 40 rows."
        );
        assert_eq!(
            a.choices,
            of(&[
                ('A', "Skip those rows"),
                ('B', "use the file's own date"),
                ('C', "stop the import"),
            ])
        );
        assert_eq!(a.notes, "Note: the old file is kept.");
        // The last one ends with its sentence.
        let a =
            read("Which? (A) Keep v1.2 (B) Move to main.rs. I would take B.").unwrap_or_default();
        assert_eq!(
            a.choices,
            of(&[('A', "Keep v1.2"), ('B', "Move to main.rs")])
        );
        assert_eq!(a.notes, "I would take B.");
    }

    #[test]
    fn answers_on_lines_of_their_own_are_read_in_the_ways_agents_write_them() {
        let two = of(&[('A', "Postgres"), ('B', "SQLite")]);
        assert_eq!(list("Which one?\n- **A.** Postgres\n- **B.** SQLite"), two);
        assert_eq!(
            list("Which one?\nOption A: Postgres\nOption B: SQLite"),
            two
        );
        assert_eq!(list("用哪个？\n（A）Postgres\n（B）SQLite"), two);
        assert_eq!(list("请选一个：\nA、Postgres；\nB、SQLite。"), two);
        let a = read("Which one?\n1. Postgres, it is there\n   already\n2. SQLite\n   in a file\n\nThe tests run on both.").unwrap_or_default();
        assert_eq!(
            a.choices,
            of(&[
                ('1', "Postgres, it is there already"),
                ('2', "SQLite in a file")
            ])
        );
        assert_eq!(a.notes, "The tests run on both.");
    }

    #[test]
    fn a_list_that_is_not_answers_stays_text() {
        for text in [
            "I did this:\n1. Read the file\n2. Ran the tests\nShall I go on?",
            "Two checks fail: (a) the lint, (b) the types. Shall I go on?",
            "Is step (B) right?",
            "Which one? (A) Postgres",
            "Which one? (A) Postgres (C) SQLite",
        ] {
            assert_eq!(list(text), [], "{text}");
        }
        assert_eq!(list("Which?\n```\n(A) x\n(B) y\n```"), []);
        assert_eq!(read("Nothing is asked here."), None);
    }

    #[test]
    fn the_question_goes_first_wherever_it_stands() {
        let a =
            read("May I delete the old file? It has 3 rows the new one lacks.").unwrap_or_default();
        assert_eq!(
            (a.question.as_str(), a.context.as_str(), a.notes.as_str()),
            (
                "May I delete the old file?",
                "",
                "It has 3 rows the new one lacks."
            )
        );
        let a = read("旧文件多 3 行。要删吗？还是留着？").unwrap_or_default();
        assert_eq!(
            (a.question.as_str(), a.context.as_str()),
            ("要删吗？还是留着？", "旧文件多 3 行。")
        );
        // A pair of marks around more than the question is not cut in two.
        assert_eq!(read("**Read this. Delete it?**"), None);
    }

    #[test]
    fn words_to_be_posted_stand_right_under_the_question() {
        let a = read("在 #4 上这样回复 chloewirth？\n\n> No. Shall I add a test?\n> It is kept.\n\n依据是 a.ts。")
            .unwrap_or_default();
        assert_eq!(a.question, "在 #4 上这样回复 chloewirth？");
        assert_eq!(
            a.quoted,
            "> No. Shall I add a test?\n> It is kept.\n\n依据是 a.ts。"
        );
        assert_eq!((a.notes.as_str(), a.quote().1), ("", false));
    }

    #[test]
    fn a_long_quote_is_cut_and_says_how_much_more_there_is() {
        let script = |n: usize| {
            let lines: Vec<String> = (1..=n).map(|i| format!("> step {i}")).collect();
            read(&format!("May I run this?\n\n{}", lines.join("\n"))).unwrap()
        };
        assert!(!script(10).quote().1);
        let a = script(20);
        let (quote, cut) = a.quote();
        assert!(cut && a.folded().2);
        assert!(quote.contains("> step 8\n") && !quote.contains("step 9"));
        assert!(quote.ends_with("> **… 还有 12 行没显示**"), "{quote}");
        // One endless line is cut inside.
        let a = read(&format!("要发吗？\n\n> {}", "很长".repeat(400))).unwrap();
        let (quote, cut) = a.quote();
        assert!(cut && quote.ends_with('…'), "{quote}");
    }

    #[test]
    fn the_end_of_a_script_opens_no_quote() {
        let rest = "Run this:\nnode -e \"\nsend();\n\"\n\nThen:\nsqlite3 a.db \"DELETE FROM b;\"";
        let a = read(&format!("Is it large enough?\n\n{rest}")).unwrap();
        assert_eq!((&*a.quoted, &*a.notes), ("", rest));
    }

    #[test]
    fn code_stands_under_the_question_about_it() {
        let code = "```bash\nmake\nls # done?\n```";
        let a = read(&format!("Tests pass. May I run this?\n\n{code}")).unwrap();
        assert_eq!(a.question, "May I run this?");
        assert_eq!((&*a.quoted, &*a.context), (code, "Tests pass."));
        let a = read(&format!("It fails:\n{code}\nWhich?\nA. Go on\nB. Stop")).unwrap();
        assert_eq!((&*a.question, a.choices.len()), ("Which?", 2));
        assert_eq!(a.quoted, format!("It fails:\n{code}"));
        assert_eq!(read(&format!("It fails:\n{code}")), None);
        assert_eq!(read("Run?\n```\nmake"), None);
        // A cut one closes its code, so what comes after is no code.
        let long = "step\n".repeat(20);
        let a = read(&format!("Run?\n```\n{long}```")).unwrap();
        let end = "step\n```\n\n**… 还有 14 行没显示**";
        assert!(a.quote().0.ends_with(end), "{}", a.quote().0);
    }

    #[test]
    fn only_what_is_not_the_question_is_folded() {
        let a = Asked {
            context: "word ".repeat(100),
            ..Asked::default()
        };
        let (context, notes, cut) = a.folded();
        assert!(
            cut && context.ends_with('…') && context.len() < 240,
            "{context}"
        );
        assert_eq!(notes, "");
    }

    #[test]
    fn words_in_quotation_marks_are_a_quote_and_not_the_question() {
        let a = read("要在 #4 上用下面这段话回复 Chloe 吗？\n\n拟发的评论：\n\"Both are in, see the \"why\" note.\n\nCould you take another look?\"\n\n意思是：两处都已改好。").unwrap_or_default();
        assert_eq!(a.question, "要在 #4 上用下面这段话回复 Chloe 吗？");
        assert_eq!(a.context, "");
        assert_eq!(
            a.quoted,
            "拟发的评论：\n> Both are in, see the \"why\" note.\n> \n> Could you take another look?\n\n意思是：两处都已改好。"
        );
        for as_is in ["\"yes\" or \"no\"", "\"open", "“a” 和 “b”", "a \"b\""] {
            assert_eq!(quotes_marked(as_is), as_is);
        }
        assert_eq!(quotes_marked("“可以”\n好"), "> 可以\n\n好");
    }
}

//! Shell code blocks in Captain's messages get a ▶ that runs them, as in Claude Code (Luke 12/21:
//! "有一个命令，我可以点一个 play，它就可以在里面跑"). The command runs in a terminal pane at its
//! block, in Captain's workspace, in the block's language: the click is their decision, so there is
//! no confirm. Once it has ended the block shows how, and the end of its output (`ran.rs`).

use std::collections::HashMap;
use std::sync::Arc;

use captain_protocol::ran::Ran;
use gpui_kit::base::MarkdownExtensions;
use gpui_kit::base::text::{MarkdownNode, markdown_ast::Node};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, Entity, EntityId, MouseButton, SharedString,
    TestSupportExt as _, Window, canvas, div, rems,
};

use super::ran::{self, Runs, Told};
use super::still::{Key, Still};
use crate::app::strip;
use crate::term::pane::TermPane;
use crate::ui::glyph::Glyph;
use crate::ui::parts;
use crate::ui::tone::Tone;
use crate::{t, tf};

/// The custom block's name in gpui-kit's Markdown tree.
const NAME: &str = "captain-run-block";

/// Fence languages that are commands for a shell. Others keep gpui-kit's own code block.
const SHELLS: &[&str] = &["sh", "bash", "zsh", "shell", "console"];

/// What the ▶ of one block does: the owner runs the command.
pub type OnRun = Arc<dyn Fn(ran::Key, Command, &mut Window, &mut App) + Send + Sync>;

/// The message a block stands in, and what its ▶ needs.
#[derive(Clone)]
#[allow(missing_debug_implementations)] // holds a closure
pub struct Place {
    pub message: EntityId,
    pub turn: String,
    pub on_run: OnRun,
    pub still: Still,
    /// The commands run before the app was started, from the history.
    pub past: Arc<HashMap<ran::Key, Ran>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Block {
    lang: String,
    code: String,
}

/// What a block runs, and in which shell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Command {
    pub text: String,
    /// The shell the block is written for; `None` is the person's own.
    pub shell: Option<&'static str>,
}

/// The command a fenced block runs. A `console` block is a transcript: when its lines carry a
/// `$ ` prompt, only those lines are commands (the rest is their output), without the prompt.
#[must_use]
pub fn command(lang: &str, code: &str) -> Option<Command> {
    let lang = lang.trim().to_ascii_lowercase();
    if !SHELLS.contains(&lang.as_str()) {
        return None;
    }
    let prompted: Vec<&str> = code.lines().filter_map(|l| l.strip_prefix("$ ")).collect();
    let cmd = if lang == "console" && !prompted.is_empty() {
        prompted.join("\n")
    } else {
        code.to_owned()
    };
    let shell = ["sh", "bash", "zsh"].into_iter().find(|s| *s == lang);
    let text = cmd.trim().to_owned();
    (!text.is_empty()).then_some(Command { text, shell })
}

/// `ext` with the shell blocks of one message drawn with ▶ and a copy button.
#[must_use]
pub fn extend(ext: MarkdownExtensions, place: Place) -> MarkdownExtensions {
    ext.block_parser(|node, _| {
        let Node::Code(code) = node else { return None };
        let lang = code.lang.clone().unwrap_or_default();
        command(&lang, &code.value)?;
        let block = Block {
            lang,
            code: code.value.clone(),
        };
        let text = block.code.clone();
        Some(MarkdownNode::new(NAME, block).text(text))
    })
    .block_renderer(NAME, move |node, _, cx| match node.data::<Block>() {
        Some(b) => render(b, block_key(node), &place, cx),
        None => div().into_any_element(),
    })
}

/// Where the block starts in its message: ids must differ between blocks of one message, or a
/// click on the second lands on the first (Mac mini check of #714).
fn block_key(node: &MarkdownNode) -> usize {
    node.source_range().map_or(0, |r| r.start)
}

fn render(b: &Block, key: usize, at: &Place, cx: &mut App) -> AnyElement {
    let cmd = command(&b.lang, &b.code).unwrap_or_default();
    let copy = b.code.clone();
    // The message above it has a group of its own; these buttons wait for this block.
    let group = SharedString::from(format!("run-block-group-{key}"));
    let runs = ran::runs(cx);
    let of = (at.turn.clone(), cmd.text.clone());
    let out = output(key, &of, &runs, at.past.get(&of), cx);
    let running = runs.read(cx).get(&of).is_some_and(|r| r.ended.is_none());
    let press = if running {
        stop_button(key, of, runs, cx)
    } else {
        run_button(key, of, cmd, at, group.clone(), cx)
    };
    v_flex()
        .id(SharedString::from(format!("run-block-{key}")))
        .group(group.clone())
        .test_support()
        .aria_label(SharedString::from(b.code.clone()))
        .my_1()
        .rounded_md()
        .border_1()
        .border_color(Tone::Border.hsla(cx))
        .bg(Tone::Background.hsla(cx))
        .child(
            h_flex()
                .px_2()
                .py_1()
                .gap_1()
                .border_b_1()
                .border_color(Tone::Border.hsla(cx))
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_color(Tone::Muted.hsla(cx))
                        .child(b.lang.clone()),
                )
                .child(
                    parts::on_hover(
                        parts::icon(
                            SharedString::from(format!("run-block-{key}-copy")),
                            Glyph::Copy,
                            t!("复制", "Copy"),
                            cx,
                        ),
                        group,
                    )
                    .small()
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                    }),
                )
                .child(press),
        )
        .child(
            div()
                .px_2()
                .py_1()
                .text_sm()
                .font_family(crate::ui::mono(cx))
                .child(b.code.trim_end().to_owned()),
        )
        .children(out)
        .into_any_element()
}

fn run_button(
    key: usize,
    of: ran::Key,
    cmd: Command,
    at: &Place,
    group: SharedString,
    cx: &App,
) -> AnyElement {
    let id: Key = (at.message.as_u64(), key);
    let (place, still) = (at.still.clone(), at.still.clone());
    let on_run = Arc::clone(&at.on_run);
    let name = SharedString::from(format!("run-block-{key}-run"));
    let run = parts::icon(name, Glyph::Run, t!("运行", "Run"), cx);
    parts::on_hover(run, group)
        .small()
        .on_click(move |_, window, cx| {
            if still.takes_press(id, cx.background_executor().now()) {
                on_run(of.clone(), cmd.clone(), window, cx);
            } else {
                strip::say(
                    t!(
                        "对话刚刚动了，没有运行。看清命令再点一次。",
                        "The chat just moved, so nothing ran. Check the command and press again."
                    ),
                    cx,
                );
            }
        })
        .child(
            canvas(
                move |b, _, cx| {
                    let now = cx.background_executor().now();
                    place.drawn(id, f32::from(b.top()), now);
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_0(),
        )
        .into_any_element()
}

fn stop_button(key: usize, of: ran::Key, runs: Entity<Runs>, cx: &App) -> AnyElement {
    parts::secondary(
        SharedString::from(format!("run-block-{key}-stop")),
        t!("停止", "Stop"),
        cx,
    )
    // As high as the ▶ it stands in for, so that the block does not jump.
    .small()
    .on_click(move |ev: &ClickEvent, _, cx| {
        // It takes the place of ▶: the second half of a double click there is not for it.
        if ev.click_count() == 1 {
            runs.update(cx, |r, cx| r.stop(&of, cx));
        }
    })
    .into_any_element()
}

/// The lines of an ended command's output that show unasked: its end, where the result is.
const LAST: usize = 6;

/// How a command's terminal lies in the message, running or opened again.
fn terminal(pane: Entity<TermPane>) -> AnyElement {
    div()
        .h(rems(14.))
        .w_full()
        // The message takes no click meant for the terminal: it selected its own words with it.
        .block_mouse_except_scroll()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(pane)
        .into_any_element()
}

fn words(key: usize, text: String, cx: &App) -> AnyElement {
    div()
        .id(SharedString::from(format!("run-block-{key}-text")))
        .test_support()
        .aria_label(SharedString::from(text.clone()))
        .px_2()
        .pb_1()
        .text_xs()
        .text_color(Tone::Muted.hsla(cx))
        .font_family(crate::ui::mono(cx))
        .child(text)
        .into_any_element()
}

/// Under the command: its terminal while it runs, then how it ended and the last of its output.
fn output(
    key: usize,
    of: &ran::Key,
    runs: &Entity<Runs>,
    past: Option<&Ran>,
    cx: &App,
) -> Option<AnyElement> {
    let all = runs.read(cx);
    let run = all.get(of);
    let ended = match run {
        Some(run) => run.ended.as_ref().map(|(ran, told)| (ran, *told)),
        None => Some((past?, Told::Yes)),
    };
    let pane = run.and_then(|r| r.pane.clone());
    let section = |label: String| {
        v_flex()
            .id(SharedString::from(format!("run-block-{key}-out")))
            .test_support()
            .aria_label(SharedString::from(label))
            .border_t_1()
            .border_color(Tone::Border.hsla(cx))
    };
    let Some((ran, told)) = ended else {
        let label = t!("运行中…", "Running…").to_owned();
        return Some(
            section(label)
                .children(pane.map(terminal))
                .into_any_element(),
        );
    };
    let (state, tone) = match ran.exit_code {
        Some(0) => (t!("✓ 已完成", "✓ Done").to_owned(), Tone::Muted),
        Some(code) => (
            tf!("✗ 失败 · 退出码 {code}", "✗ Failed · exit code {code}"),
            Tone::Failed,
        ),
        None => (t!("■ 已停止", "■ Stopped").to_owned(), Tone::Muted),
    };
    let lines: Vec<&str> = ran.output.lines().collect();
    let more = lines.len() > LAST;
    let open = more && all.is_open(of);
    let shown = if open {
        // The terminal has all of it, with its colours; after a restart there is what Quoll got.
        pane.map_or_else(|| words(key, ran.output.clone(), cx), terminal)
    } else {
        words(
            key,
            lines[lines.len().saturating_sub(LAST)..].join("\n"),
            cx,
        )
    };
    let toggle = more.then(|| {
        let (runs, of) = (runs.clone(), of.clone());
        let label = if open {
            t!("收起", "Show less")
        } else {
            t!("全部输出", "Show all")
        };
        parts::quiet(SharedString::from(format!("run-block-{key}-all")), label)
            .on_click(move |_, _, cx| runs.update(cx, |r, cx| r.toggle(&of, cx)))
    });
    let again = (told == Told::No).then(|| {
        let (runs, of) = (runs.clone(), of.clone());
        parts::secondary(
            SharedString::from(format!("run-block-{key}-tell")),
            t!("没告诉到 Quoll，再试一次", "Quoll was not told. Try again"),
            cx,
        )
        .on_click(move |_, _, cx| runs.update(cx, |r, cx| r.tell(&of, cx)))
    });
    let head = h_flex()
        .px_2()
        .py_1()
        .gap_2()
        .text_xs()
        .child(
            div()
                .flex_1()
                .text_color(tone.hsla(cx))
                .child(state.clone()),
        )
        .children(again)
        .children(toggle);
    let has_words = !lines.is_empty();
    Some(
        section(state)
            .child(head)
            .when(has_words, |d| d.child(shown))
            .into_any_element(),
    )
}

/// Goes to the workspace and starts the person's login shell for its PATH, as in their own terminal. A block written for another shell replaces that one with its own: zsh ran
/// the rest of a bash script after `read -p` and `shopt` had failed in it (C20, 12/22).
const SCRIPT: &str = r#"cd "$1" 2>/dev/null || cd
[ -n "$4" ] || exec "$2" -lic "$3"
export CAPTAIN_RUN="$3"
exec "$2" -lic "exec env -u CAPTAIN_RUN $4 -c \"\$CAPTAIN_RUN\"""#;

/// The program that runs `cmd` in `dir` for a person whose login shell is `login`.
#[must_use]
pub fn argv(cmd: &Command, dir: &str, login: &str) -> Vec<String> {
    let own = login.rsplit('/').next();
    let other = cmd.shell.filter(|s| own != Some(*s)).unwrap_or_default();
    ["/bin/sh", "-c", SCRIPT, "sh", dir, login, &cmd.text, other]
        .map(str::to_owned)
        .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_shell_blocks_run_and_console_runs_its_prompted_lines() {
        let text = |lang, code| command(lang, code).map(|c| c.text);
        assert_eq!(text("bash", "ls -la\n").as_deref(), Some("ls -la"));
        assert_eq!(text("ZSH", "a\nb").as_deref(), Some("a\nb"));
        assert_eq!(text("rust", "fn main() {}"), None);
        assert_eq!(text("", "ls"), None);
        assert_eq!(text("sh", "  \n"), None);
        assert_eq!(
            text("console", "$ cargo test\nok\n$ git status\nclean").as_deref(),
            Some("cargo test\ngit status")
        );
        assert_eq!(text("console", "make").as_deref(), Some("make"));
    }

    #[test]
    fn a_block_runs_in_the_shell_it_is_written_for() {
        let other = |lang, login| argv(&command(lang, "x").unwrap(), "/w", login)[7].clone();
        assert_eq!(other("bash", "/bin/zsh"), "bash");
        assert_eq!(other("sh", "/bin/zsh"), "sh");
        // Their own shell runs it directly, with their aliases and functions.
        assert_eq!(other("zsh", "/bin/zsh"), "");
        assert_eq!(other("console", "/bin/zsh"), "");
        assert_eq!(other("shell", "/opt/homebrew/bin/fish"), "");
    }

    #[test]
    fn the_command_runs_in_the_workspace_with_its_quotes_kept() {
        let a = argv(
            &command("sh", "echo 'hi there'").unwrap(),
            "/w s",
            "/bin/zsh",
        );
        assert_eq!(a[4..7], ["/w s", "/bin/zsh", "echo 'hi there'"]);
        // The script itself never contains the command: no quoting to get wrong.
        assert!(!a[2].contains("hi there"));
    }
}

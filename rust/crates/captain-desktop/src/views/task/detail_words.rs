//! A brief that is laid out like a document: leaders write headings, tables and flowcharts into it.
//! The detail showed them as typed, a drawing as its source (a real task's brief, 12/30).

/// Whether `brief` has something that says nothing as typed.
#[must_use]
pub fn laid_out(brief: &str) -> bool {
    brief
        .lines()
        .any(|l| is_heading(l) || is_fence(l) || l.trim_start().starts_with('|'))
}

/// What a folded one shows: its words up to the first drawing or table, headings without their signs.
#[must_use]
pub fn opening(brief: &str) -> String {
    let words = brief
        .lines()
        .take_while(|l| !is_fence(l) && !l.trim_start().starts_with('|'));
    let mut out: Vec<&str> = Vec::new();
    let mut said = 0;
    for l in words {
        let heading = is_heading(l);
        out.push(if heading {
            l.trim_start_matches('#').trim()
        } else {
            l
        });
        // Not a heading with nothing under it.
        if !heading && !l.trim().is_empty() {
            said = out.len();
        }
    }
    // Only headings before the drawing.
    if said > 0 {
        out.truncate(said);
    }
    out.join("\n").trim().to_owned()
}

fn is_heading(l: &str) -> bool {
    let rest = l.trim_start_matches('#');
    (1..=6).contains(&(l.len() - rest.len())) && rest.starts_with(' ')
}

fn is_fence(l: &str) -> bool {
    l.trim_start().starts_with("```")
}

#[cfg(any(target_os = "macos", captain_desktop_linux))]
pub use drawn::Words;

#[cfg(any(target_os = "macos", captain_desktop_linux))]
mod drawn {
    use gpui_kit::base::MarkdownExtensions;
    use gpui_kit::base::text::{SelectionFormat, TextView};
    use gpui_kit::component::text::TextViewState;
    use gpui_kit::prelude::*;
    use gpui_kit::{App, Entity, StyleRefinement, rems};

    use crate::ui::diagram::with_diagrams;
    use crate::views::captain::links;
    use crate::views::reader::text::said;

    /// A brief laid out; it keeps its state, so a selection in it survives a redraw.
    #[derive(Debug, Default)]
    pub struct Words(Option<(String, Entity<TextViewState>)>);

    impl Words {
        pub fn set(&mut self, brief: Option<&str>, cx: &mut App) {
            let brief = brief.filter(|b| super::laid_out(b));
            if self.0.as_ref().map(|(of, _)| of.as_str()) == brief {
                return;
            }
            self.0 = brief.map(|b| {
                // An agent's text must not make the app fetch a picture.
                let words = said(b).replace("![", "!\\[");
                (
                    b.to_owned(),
                    cx.new(|cx| TextViewState::markdown(&words, cx)),
                )
            });
        }

        #[must_use]
        pub fn draw(&self, cx: &App) -> Option<TextView> {
            let (_, state) = self.0.as_ref()?;
            let style = crate::ui::markdown::style(cx)
                .with_heading(|_| StyleRefinement::default().text_size(rems(0.875)));
            Some(
                TextView::new(state)
                    .style(style)
                    .selection_format(SelectionFormat::SourceAcrossStyles)
                    .markdown_extensions(with_diagrams(
                        MarkdownExtensions::default().raw_html(false),
                    ))
                    .on_link_click(|url, ev, _, cx| {
                        if !ev.is_right_click() {
                            links::follow(url, None, cx);
                        }
                    }),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folded_brief_shows_its_words() {
        let brief =
            "Pick folders.\n\n### How it works\n\n```mermaid\nflowchart LR\n```\nThen more.";
        assert!(laid_out(brief));
        assert_eq!(opening(brief), "Pick folders.");
        assert_eq!(opening("# Goal\nIt opens.\n## Next\n"), "Goal\nIt opens.");
        assert_eq!(opening("## Flow\n```\na\n```"), "Flow");
        assert!(!laid_out("- one\n- #2 is open\n#hash"));
    }
}

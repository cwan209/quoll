//! The pictures on icon buttons ([`super::parts::icon`]), from Lucide 1.43.0 as gpui-kit bundles it
//! (`icons/LICENSE-LUCIDE`). Our own copies: gpui-kit embeds a hundred of them by default, and only
//! some of these are among them.

use gpui_kit::component::Icon;

macro_rules! glyphs {
    ($($(#[$doc:meta])* $name:ident = $file:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Glyph { $($(#[$doc])* $name,)* }

        impl Glyph {
            #[cfg(test)]
            const ALL: &[Self] = &[$(Self::$name,)*];

            const fn svg(self) -> &'static [u8] {
                match self {
                    $(Self::$name => include_bytes!(concat!("icons/", $file, ".svg")),)*
                }
            }
        }
    };
}

glyphs! {
    Bug = "bug",
    Terminal = "square-terminal",
    Chat = "message-circle",
    Copy = "copy",
    Run = "play",
    AddImage = "image-plus",
    Mic = "mic",
    Split = "square-split-horizontal",
    PanelHide = "panel-bottom-close",
    PanelShow = "panel-bottom-open",
    /// Leaves the app: a pull request in the browser, a file in its own program.
    External = "external-link",
    Quote = "quote",
    Library = "book-open",
    Connectors = "plug",
    /// The archive's page: past tasks. Not the box, which archives a task from its row right above.
    Past = "folder-clock",
    Settings = "settings",
    New = "square-pen",
    Code = "square-code",
    Tree = "list-tree",
    BreakDown = "split",
    Edit = "pencil",
    Archive = "archive",
    Restore = "archive-restore",
    Delete = "trash",
    Refresh = "refresh-cw",
    Fit = "maximize",
    Close = "x",
    Plus = "plus",
    Minus = "minus",
    Up = "arrow-up",
    Down = "arrow-down",
    Search = "search",
    Calendar = "calendar",
    Check = "check",
    OpenAll = "unfold-vertical",
    CloseAll = "fold-vertical",
    /// Whose page a link leads to (`icons/LICENSE-SIMPLE-ICONS`); [`Glyph::Link`] for any other.
    Jira = "jira",
    Confluence = "confluence",
    GitHub = "github",
    Figma = "figma",
    Link = "link",
    NoTests = "flask-conical-off",
    PullRequest = "git-pull-request",
    PullRequestDraft = "git-pull-request-draft",
    PullRequestClosed = "git-pull-request-closed",
    PullRequestMerged = "git-merge",
}

impl Glyph {
    #[must_use]
    pub fn icon(self) -> Icon {
        Icon::default().data(self.svg())
    }
}

#[cfg(test)]
mod tests {
    use super::Glyph;

    /// One in a fixed colour would not show on the other theme.
    #[test]
    fn every_glyph_takes_the_colour_of_its_button() {
        for g in Glyph::ALL {
            let svg = String::from_utf8_lossy(g.svg());
            assert!(svg.starts_with("<svg"), "{g:?}");
            assert!(svg.contains(r#"="currentColor""#), "{g:?}");
        }
    }
}

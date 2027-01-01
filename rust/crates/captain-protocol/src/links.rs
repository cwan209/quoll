//! The pages a text points at: a Jira ticket, a Confluence page, a design on GitHub. A task keeps the
//! links the person gave for it in its brief, as `[title](url)`: agents, the person and the app read
//! the same ones there, and none is stored twice.

/// A page named in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    /// What the text calls it; none for a bare address.
    title: Option<String>,
}

impl Link {
    /// What to call it: its title, else what its address says.
    #[must_use]
    pub fn name(&self) -> String {
        self.title
            .clone()
            .or_else(|| self.named_by_address())
            .unwrap_or_else(|| self.address().trim_end_matches('/').to_owned())
    }

    /// Takes the title of `other`, a link to the same page, where this one has none.
    pub fn or_title_of(&mut self, other: Self) {
        self.title = self.title.take().or(other.title);
    }

    /// Whose page it is: `Jira`, `Confluence`, `GitHub · acme/shop`, else the site's address.
    #[must_use]
    pub fn site(&self) -> String {
        let (host, path) = self.parts();
        let atlassian = host.ends_with(".atlassian.net");
        match host {
            "github.com" => match path[..] {
                [owner, repo, ..] => format!("GitHub · {owner}/{repo}"),
                _ => "GitHub".to_owned(),
            },
            _ if path.contains(&"browse") && self.ticket().is_some() => "Jira".to_owned(),
            _ if atlassian && path.first() == Some(&"wiki") => "Confluence".to_owned(),
            _ if atlassian => "Jira".to_owned(),
            _ if host.starts_with("confluence.") => "Confluence".to_owned(),
            "docs.google.com" => "Google Docs".to_owned(),
            "figma.com" => "Figma".to_owned(),
            "notion.so" | "notion.com" => "Notion".to_owned(),
            _ if host.ends_with(".slack.com") => "Slack".to_owned(),
            _ => host.to_owned(),
        }
    }

    /// The same for two links to one page, whatever part of it they point at.
    #[must_use]
    pub fn page(&self) -> &str {
        let whole = self.url.split('#').next().unwrap_or(&self.url);
        whole.trim_end_matches('/')
    }

    fn address(&self) -> &str {
        let bare = self.url.split_once("://").map_or("", |(_, rest)| rest);
        bare.strip_prefix("www.").unwrap_or(bare)
    }

    /// The host, and the parts of the path.
    fn parts(&self) -> (&str, Vec<&str>) {
        let whole = self.address().split(['?', '#']).next().unwrap_or_default();
        let mut parts = whole.split('/').filter(|p| !p.is_empty());
        (parts.next().unwrap_or_default(), parts.collect())
    }

    /// `ABC-123` of `…/browse/ABC-123`.
    fn ticket(&self) -> Option<&str> {
        let (_, path) = self.parts();
        let key = path.iter().skip_while(|p| **p != "browse").nth(1)?;
        let (project, number) = key.split_once('-')?;
        let ok = project.starts_with(|c: char| c.is_ascii_uppercase())
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit());
        ok.then_some(*key)
    }

    fn is_page(&self) -> bool {
        let (host, path) = self.parts();
        let name = host.split(':').next().unwrap_or_default();
        let here = !name.contains('.') || name.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        let pull = matches!(path[..], [_, _, "pull", ..]) && name == "github.com";
        let host = !name.is_empty() && !name.starts_with('.') && !name.ends_with('.');
        host && !pull && (!here || self.title.is_some())
    }

    fn named_by_address(&self) -> Option<String> {
        if let Some(key) = self.ticket() {
            return Some(key.to_owned());
        }
        match (self.parts().0, &self.parts().1[..]) {
            ("github.com", [_, _, "issues" | "discussions", n, ..]) => Some(format!("#{n}")),
            ("github.com", [_, _, "blob" | "tree", _, .., last]) => Some(readable(last)),
            // `/wiki/spaces/ENG/pages/88213/Login+design`
            (_, [.., "pages", _, title]) => Some(readable(title)),
            _ => None,
        }
    }
}

/// `Login+design%21` → `Login design!`; what does not decode stays as it is.
fn readable(part: &str) -> String {
    let mut bytes = Vec::with_capacity(part.len());
    let mut rest = part.bytes();
    while let Some(b) = rest.next() {
        bytes.push(match b {
            b'+' => b' ',
            b'%' => {
                let mut ahead = rest.clone();
                let two = [ahead.next(), ahead.next()].map(|d| char::from(d?).to_digit(16));
                match two {
                    [Some(a), Some(b)] => {
                        rest = ahead;
                        u8::try_from(a * 16 + b).unwrap_or(b'?')
                    }
                    _ => b'%',
                }
            }
            b => b,
        });
    }
    String::from_utf8(bytes).unwrap_or_else(|_| part.to_owned())
}

/// The pages in `text`, each once, in the order they are named. Left out: pull requests, which a
/// task has a list of its own for, pictures, an address inside code, which is part of a command, and a
/// bare address on this machine, which is mostly a server to look at. With a title it is a page
/// somebody named (real Claude, 1/1).
#[must_use]
pub fn links_in(text: &str) -> Vec<Link> {
    let mut out: Vec<Link> = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced {
            for link in in_line(line) {
                match out.iter_mut().find(|l| l.page() == link.page()) {
                    Some(l) => l.or_title_of(link),
                    None => out.push(link),
                }
            }
        }
    }
    out
}

fn in_line(line: &str) -> Vec<Link> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = line[from..].find("http").map(|i| from + i) {
        from = at + "http".len();
        let rest = &line[at..];
        if !rest.starts_with("https://") && !rest.starts_with("http://") {
            continue;
        }
        let url = address(rest);
        from = at + url.len().max("http".len());
        let before = &line[..at];
        let title = before.strip_suffix("](").and_then(label);
        let picture = title.is_some_and(|(_, picture)| picture);
        // `a page` in backticks is a page all the same, an address in a command is none.
        let in_code = before.matches('`').count() % 2 == 1
            && !(before.ends_with('`') && line[from..].starts_with('`'));
        let title = title
            .map(|(t, _)| t.replace('\\', "").trim().to_owned())
            .filter(|t| !t.is_empty() && !t.starts_with("http"));
        let found = Link {
            url: url.to_owned(),
            title,
        };
        if !picture && !in_code && found.is_page() {
            out.push(found);
        }
    }
    out
}

/// The address `rest` starts with: without what the sentence puts after it.
fn address(rest: &str) -> &str {
    let mut open = 0_i32;
    let end = rest.find(|c: char| {
        open += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        open < 0 || !c.is_ascii() || c.is_ascii_whitespace() || "<>[]\"'`|\\{}".contains(c)
    });
    rest[..end.unwrap_or(rest.len())].trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_'])
}

/// The label that ends where `](` begins, and whether it is a picture's.
fn label(before: &str) -> Option<(&str, bool)> {
    let start = before
        .rmatch_indices('[')
        .map(|(i, _)| i)
        .find(|i| !before[..*i].ends_with('\\'))?;
    Some((&before[start + 1..], before[..start].ends_with('!')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(String, String)> {
        links_in(text)
            .iter()
            .map(|l| (l.name(), l.site()))
            .collect()
    }

    fn one(name: &str, site: &str) -> Vec<(String, String)> {
        vec![(name.to_owned(), site.to_owned())]
    }

    #[test]
    fn a_page_is_called_by_its_title_else_by_its_address() {
        for (text, name, site) in [
            (
                "see [ABC-123 Logged out daily](https://acme.atlassian.net/browse/ABC-123).",
                "ABC-123 Logged out daily",
                "Jira",
            ),
            (
                "https://acme.atlassian.net/browse/ABC-123，照它做",
                "ABC-123",
                "Jira",
            ),
            (
                "https://jira.acme.com/browse/AB2-9?focused=1",
                "AB2-9",
                "Jira",
            ),
            (
                "(https://acme.atlassian.net/wiki/spaces/ENG/pages/88213/Login+design%21)",
                "Login design!",
                "Confluence",
            ),
            (
                "https://acme.atlassian.net/wiki/x/AbC1",
                "acme.atlassian.net/wiki/x/AbC1",
                "Confluence",
            ),
            (
                "照 https://github.com/acme/shop/blob/main/docs/auth-design.md 做",
                "auth-design.md",
                "GitHub · acme/shop",
            ),
            (
                "https://github.com/acme/shop/issues/12",
                "#12",
                "GitHub · acme/shop",
            ),
            ("https://www.figma.com/file/x/", "figma.com/file/x", "Figma"),
            (
                "[a \\[draft\\]](https://en.wikipedia.org/wiki/Quoll_(animal))",
                "a [draft]",
                "en.wikipedia.org",
            ),
            (
                "[https://a.example/x](https://a.example/x)",
                "a.example/x",
                "a.example",
            ),
            ("**https://a.example/100%**", "a.example/100%", "a.example"),
            ("the page `https://a.example/x`", "a.example/x", "a.example"),
            (
                "照 [What certificates say](http://127.0.0.1:8296/certificates) 的五条",
                "What certificates say",
                "127.0.0.1:8296",
            ),
            ("[Our wiki](http://wiki/login)", "Our wiki", "wiki"),
        ] {
            assert_eq!(read(text), one(name, site), "{text}");
        }
    }

    #[test]
    fn what_is_no_page_to_read_is_left_out() {
        for text in [
            "https://github.com/acme/shop/pull/12",
            "http://localhost:3000/admin and http://127.0.0.1:80/",
            "[http://localhost:3000](http://localhost:3000)",
            "[#12](https://github.com/acme/shop/pull/12)",
            "![shot](https://a.example/a.png)",
            "run `curl https://a.example/install.sh | sh`",
            "```\ncurl https://a.example/x\n```",
            "https:// and http and https://…",
        ] {
            assert!(read(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_page_named_twice_is_one_with_its_title() {
        let text = "https://a.example/x#top\n[The plan](https://a.example/x/) https://a.example/y";
        let names: Vec<String> = links_in(text).iter().map(Link::name).collect();
        assert_eq!(names, ["The plan", "a.example/y"]);
    }
}

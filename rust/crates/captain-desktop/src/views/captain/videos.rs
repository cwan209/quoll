//! The videos a message names, however it does: a link, a path in the sentence or in backticks, or
//! written as a picture. Each gets a cover under the words (Luke 12/31).

use std::ops::Range;

use captain_web::video::is_named;

use super::path_links::paths_in;
use crate::ui::paths::{PathRef, Target, from_uri};

/// More in one message stay links: covers would push the words out of sight.
const MOST: usize = 6;

/// The videos `text` names outside code blocks, as written there, in their order. Which of them exist
/// is for the caller to find out.
#[must_use]
pub fn named(text: &str) -> Vec<(String, PathRef)> {
    // Asked for every message each time the chat changes, and few name one.
    let lower = text.to_ascii_lowercase();
    if ![".mp4", ".mov", ".m4v"].iter().any(|e| lower.contains(e)) {
        return Vec::new();
    }
    let words = without_blocks(text);
    // What is between links: a part of a name with a space reads as a path of its own.
    let (mut prose, mut from) = (String::new(), 0);
    for (link, _) in links(&words) {
        prose.push_str(words.get(from..link.start).unwrap_or_default());
        prose.push(' ');
        from = link.end;
    }
    prose.push_str(&words[from..]);
    let mut found: Vec<_> = links(&words)
        .map(|(_, d)| d)
        .filter_map(|d| match from_uri(d)? {
            Target::File(files) => Some((d.to_owned(), files.into_iter().next()?)),
            Target::Url(_) => None,
        })
        .chain(paths_in(&prose))
        .filter(|(_, p)| p.line.is_none() && is_named(p.path.as_ref()))
        .collect();
    found.sort_by_key(|(written, _)| words.find(written.as_str()));
    found.dedup_by(|a, b| a.1 == b.1);
    found
}

/// Those `named` that `file` knows, each file once.
pub fn shown<T: PartialEq>(text: &str, file: impl Fn(&str) -> Option<T>) -> Vec<T> {
    let mut all = Vec::new();
    for (written, _) in named(text) {
        if let Some(video) = file(&written)
            && !all.contains(&video)
            && all.len() < MOST
        {
            all.push(video);
        }
    }
    all
}

/// `![words](demo.mp4)` as a link: a video is no picture, and showed as a broken one.
#[must_use]
pub fn as_link(line: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find("![") {
        let (before, picture) = rest.split_at(at);
        out.push_str(before);
        let video = links(picture)
            .next()
            .map(|(_, d)| d)
            .filter(|d| is_named(d.as_ref()));
        // Only its own destination: `![` may be left open, with a link after it.
        let own = picture
            .find("](")
            .is_some_and(|e| !picture[2..e].contains('['));
        rest = match video.filter(|_| own) {
            Some(video) if picture.starts_with("![](") => {
                out.push('[');
                out.push_str(video.rsplit('/').next().unwrap_or(video));
                &picture[2..]
            }
            Some(_) => {
                out.push('[');
                &picture[2..]
            }
            None => {
                out.push_str("![");
                &picture[2..]
            }
        };
    }
    out.push_str(rest);
    (out != line).then_some(out)
}

/// The Markdown links and pictures in `text`, from the bracket to the end of where they lead, and
/// that: `(a.mp4)`, `(<a b.mp4>)`, `(a.mp4 "title")`.
fn links(text: &str) -> impl Iterator<Item = (Range<usize>, &str)> {
    text.match_indices("](").filter_map(|(at, _)| {
        let start = text[..at].rfind('[').unwrap_or(at);
        let to = at + 2;
        let rest = text[to..].lines().next()?;
        let (dest, end) = match rest.strip_prefix('<') {
            Some(inner) => (inner.split_once('>')?.0, 2),
            None => (rest.split_once([')', ' '])?.0, 0),
        };
        Some((start..to + dest.len() + end, dest))
    })
}

fn without_blocks(text: &str) -> String {
    let mut code = false;
    let lines = text.lines().filter(|line| {
        let fence = line.trim_start().starts_with("```");
        code ^= fence;
        !(code || fence)
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        named(text).into_iter().map(|(_, p)| p.path).collect()
    }

    #[test]
    fn every_way_to_name_a_video_counts_once() {
        assert_eq!(
            names("看 [演示](/a/one.mp4)，`/a/two.mov` 和 /a/three.M4V。"),
            ["/a/one.mp4", "/a/two.mov", "/a/three.M4V"]
        );
        assert_eq!(names("![x](/a/one.mp4)"), ["/a/one.mp4"]);
        assert_eq!(names("[x](</a b/登录 1.mp4>)"), ["/a b/登录 1.mp4"]);
        assert_eq!(names("[x](/a%20b/1.mp4)")[0], "/a b/1.mp4");
        assert_eq!(names("demo.mp4"), ["demo.mp4"]);
        assert_eq!(
            names("[a.mp4](</x y/a.mp4>) b.mp4"),
            ["/x y/a.mp4", "b.mp4"]
        );
    }

    #[test]
    fn what_is_no_file_here_or_is_code_does_not() {
        for text in [
            "https://a.b/c.mp4",
            "[x](https://a.b/c.mp4)",
            "```bash\nffmpeg -i a.mov /a/b.mp4\n```",
            "[notes](/a/mp4.md) and .mp4 files",
            "/a/b.webm",
        ] {
            assert!(named(text).is_empty(), "{text}: {:?}", named(text));
        }
    }

    #[test]
    fn a_file_named_twice_is_shown_once_and_a_long_list_ends() {
        let there = |w: &str| Some(w.trim_start_matches("./").to_owned());
        assert_eq!(shown("./a.mp4 a.mp4 b.mp4", there), ["a.mp4", "b.mp4"]);
        assert!(shown("a.mp4", |_| None::<String>).is_empty());
        let many: Vec<_> = (0..9).map(|i| format!("{i}.mp4")).collect();
        assert_eq!(shown(&many.join(" "), there).len(), MOST);
    }

    #[test]
    fn a_video_written_as_a_picture_is_a_link() {
        let link = |line| as_link(line).unwrap_or_else(|| "as it was".to_owned());
        assert_eq!(link("看 ![演示](/a/b.mp4)"), "看 [演示](/a/b.mp4)");
        assert_eq!(link("![](/a/b.mp4)"), "[b.mp4](/a/b.mp4)");
        assert_eq!(
            link("![a](/a.png) ![b](/b.mov)"),
            "![a](/a.png) [b](/b.mov)"
        );
        assert_eq!(link("![a](/a.png)"), "as it was");
        assert_eq!(link("wow![ see [b](/b.mov)"), "as it was");
    }
}

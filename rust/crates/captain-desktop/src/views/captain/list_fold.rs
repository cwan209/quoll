//! Quoll's list of PRs names every open one, for it takes the place of the list before; on a day
//! with 22 of them two were news (1/2). The chat shows what is new, the rest is a click away.

use std::collections::BTreeSet;

/// Fewer than this hidden would only cost a click.
const WORTH_IT: usize = 3;

/// A list as it is shown before the person opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fold {
    pub shown: String,
    /// The PRs that only the whole list names.
    pub hidden: usize,
}

/// The PRs a text names, in its order: `#12` or `…/pull/12`.
fn prs(text: &str) -> Vec<u64> {
    let ends = |mark: &str| {
        let found = text.match_indices(mark);
        found.map(|(at, m)| at + m.len()).collect::<Vec<_>>()
    };
    let mut at = ends("#");
    at.extend(ends("/pull/"));
    at.sort_unstable();
    at.into_iter()
        .filter_map(|at| {
            let rest = text.get(at..)?;
            let end = rest.find(|c: char| !c.is_ascii_digit());
            rest[..end.unwrap_or(rest.len())].parse().ok()
        })
        .collect()
}

/// What only leads over to lines below it: `**可以合并**`, `## 等着`, `Waiting:`.
fn heading(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('#') || line.starts_with("**") && line.ends_with("**") || {
        line.trim_end_matches('*').ends_with([':', '：'])
    }
}

/// The news of a list: its first line says it all (the daemon asks for that), so what stays is that
/// one, the lines of the PRs it names, warnings, and lines that are about no PR. None when that
/// leaves little out, or the first line names no PR to tell the others from.
#[must_use]
pub fn fold(text: &str) -> Option<Fold> {
    if text.contains("```") || text.lines().any(|l| l.trim_start().starts_with('|')) {
        return None;
    }
    let mut lines = text.lines().skip_while(|l| l.trim().is_empty());
    let first = lines.next()?;
    let news: BTreeSet<u64> = prs(first).into_iter().collect();
    if news.is_empty() {
        return None;
    }
    let mut shown = vec![first];
    let mut seen = news.clone();
    let mut all = news.clone();
    let mut kept = true;
    for line in lines {
        let named = prs(line);
        all.extend(&named);
        if line.trim().is_empty() {
            if shown.last().is_some_and(|l| !l.trim().is_empty()) {
                shown.push("");
            }
            continue;
        }
        // An indented line belongs to the one above it.
        if !line.starts_with([' ', '\t']) {
            kept = line.contains('⚠')
                || named
                    .first()
                    .map_or_else(|| !heading(line), |n| news.contains(n));
        }
        if kept {
            seen.extend(&named);
            shown.push(line);
        }
    }
    let hidden = all.difference(&seen).count();
    (hidden >= WORTH_IT).then(|| Fold {
        shown: shown.join("\n").trim_end().to_owned(),
        hidden,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "新的：礼品券第一部分 [#934](https://github.com/a/b/pull/934) 可以合并\n\n\
        **可以合并**\n\
        - 🙋 [#934 开礼品券和列表](https://github.com/a/b/pull/934)\n  替你定的：券不过期\n\
        - 🙋 [#930 老师课表页](https://github.com/a/b/pull/930)\n  先看手机上的样子\n\
        - 🙋 #911 去掉空格\n\n\
        ⚠️ #930 和 #934 都改了菜单，后合的那个要先小改\n\n\
        ⏳ 先等等：#931、#866";

    #[test]
    fn a_list_shows_what_is_new_and_counts_the_rest() {
        let fold = fold(LIST).unwrap();
        assert_eq!(
            fold.shown,
            "新的：礼品券第一部分 [#934](https://github.com/a/b/pull/934) 可以合并\n\n\
             - 🙋 [#934 开礼品券和列表](https://github.com/a/b/pull/934)\n  替你定的：券不过期\n\n\
             ⚠️ #930 和 #934 都改了菜单，后合的那个要先小改"
        );
        // #930 is named in the warning.
        assert_eq!(fold.hidden, 3);
    }

    #[test]
    fn nothing_is_hidden_when_that_saves_nothing_or_would_hide_news() {
        assert_eq!(fold("#7 可以合并\n- #7 登录\n- #8 搜索\n- #9 导出"), None);
        // Which ones are new is not said.
        assert_eq!(fold("四个都能合并了\n- #1\n- #2\n- #3\n- #4"), None);
        assert_eq!(
            fold("#1 新\n\n| a | b |\n| - | - |\n| #2 | #3 |\n| #4 | #5 |"),
            None
        );
        assert_eq!(fold(""), None);
    }

    #[test]
    fn a_line_about_no_pr_stays() {
        let f = fold("#1 可以合并\n- #2\n- #3\n- #4\n\n合并前先停一下店里的导入。").unwrap();
        assert!(f.shown.ends_with("合并前先停一下店里的导入。"), "{f:?}");
    }
}

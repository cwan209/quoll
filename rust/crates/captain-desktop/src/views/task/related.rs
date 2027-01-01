//! The pages a task and its subtasks name in their texts (tickets, designs, documents), as one list
//! to browse (Luke 12/31: "I just want a place to browse all the related links").

use captain_protocol::links::{Link, links_in};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::store::model::{Data, Node};

/// One page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub url: String,
    pub title: String,
    /// Whose page it is, and the subtask when only that one names it.
    pub note: String,
    /// Whose page it is, for its picture.
    pub site: String,
}

/// The whole texts of the tree: the store's list holds only their start.
#[must_use]
pub fn call(root: &str) -> (&'static str, Value) {
    ("task.tree", json!({"rootId": root, "depth": 32}))
}

/// Changes when a text in the tree of `root` may have.
#[must_use]
pub fn stamp(d: &Data, root: &str) -> Vec<(String, u64)> {
    let its = d.nodes.iter().filter(|n| d.root_of(&n.id) == root);
    its.map(|n| (n.id.clone(), n.version)).collect()
}

/// The tasks in [`call`]'s answer; an unreadable one is no tasks.
#[must_use]
pub fn tasks(answer: &Value) -> Vec<Node> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Tree {
        nodes: Vec<Node>,
    }
    serde_json::from_value::<Tree>(answer.clone())
        .map(|t| t.nodes)
        .unwrap_or_default()
}

/// The pages the tree of `root` names, those of the main task first.
#[must_use]
pub fn rows(root: &str, tasks: &[Node]) -> Vec<Row> {
    let main = tasks.iter().filter(|n| n.id == root);
    let rest = tasks.iter().filter(|n| n.id != root);
    // Each page with the tasks that name it. A later title is taken where the first has none.
    let mut found: Vec<(Link, Vec<&Node>)> = Vec::new();
    for n in main.chain(rest) {
        for link in links_in(&format!("{}\n\n{}", n.brief, n.acceptance)) {
            if let Some((first, by)) = found.iter_mut().find(|(l, _)| l.page() == link.page()) {
                first.or_title_of(link);
                by.push(n);
            } else {
                found.push((link, vec![n]));
            }
        }
    }
    let row = |(link, by): (Link, Vec<&Node>)| {
        let site = link.site();
        let only = match by[..] {
            [n] if n.id != root => Some(n.title.as_str()),
            _ => None,
        };
        Row {
            title: link.name(),
            note: only.map_or_else(|| site.clone(), |t| format!("{site} · {t}")),
            url: link.url,
            site,
        }
    };
    found.into_iter().map(row).collect()
}

/// The `task.update` that adds the page in `typed` to the main task `n`, as just read; `None` when
/// there is no page in it. The brief is where its agents look, and they are told that it changed.
#[must_use]
pub fn add(n: &Node, typed: &str) -> Option<(&'static str, Value)> {
    let mut typed = typed.trim().to_owned();
    if links_in(&typed).is_empty() {
        // An address on this machine or in the company's network counts once it has a title.
        let (_, name) = typed.split_once("://")?;
        typed = format!("[{name}]({typed})");
        if links_in(&typed).is_empty() {
            return None;
        }
    }
    let brief = format!("{}\n\n{typed}", n.brief.trim_end());
    Some((
        "task.update",
        json!({"id": n.id, "expectVersion": n.version, "patch": {"brief": brief.trim_start()}}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, title: &str, brief: &str) -> Node {
        Node {
            id: id.into(),
            title: title.into(),
            brief: brief.into(),
            version: 3,
            ..Node::default()
        }
    }

    #[test]
    fn a_page_is_one_row_with_the_subtask_that_alone_names_it() {
        let ticket = "https://acme.atlassian.net/browse/ABC-1";
        let tasks = [
            node(
                "t_2",
                "登录页",
                &format!("[掉线]({ticket}) https://www.figma.com/file/x"),
            ),
            node("t_1", "登录", &format!("{ticket}\nhttps://a.example/x")),
        ];
        let rows = rows("t_1", &tasks);
        let said: Vec<_> = rows
            .iter()
            .map(|r| (r.title.as_str(), r.note.as_str(), r.site.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                ("掉线", "Jira", "Jira"),
                ("a.example/x", "a.example", "a.example"),
                ("figma.com/file/x", "Figma · 登录页", "Figma"),
            ]
        );
        assert_eq!(rows[0].url, ticket);
    }

    #[test]
    fn a_page_is_added_to_the_brief() {
        let n = node("t_1", "登录", "七天。\n");
        let (method, p) = add(&n, " https://a.example/x ").unwrap();
        assert_eq!(method, "task.update");
        assert_eq!(p["patch"]["brief"], "七天。\n\nhttps://a.example/x");
        assert_eq!(p["expectVersion"], 3);
        assert_eq!(add(&n, "a.example"), None);
        // One on this machine is a page because somebody added it, and the list shows it.
        let (_, p) = add(&n, "http://127.0.0.1:8296/certificates").unwrap();
        let brief = p["patch"]["brief"].as_str().unwrap();
        let shown = rows("t_1", &[node("t_1", "登录", brief)]);
        assert_eq!(shown[0].url, "http://127.0.0.1:8296/certificates");
        assert_eq!(shown[0].title, "127.0.0.1:8296/certificates");
        assert_eq!(add(&n, "https://github.com/acme/shop/pull/12"), None);
        assert_eq!(add(&n, "see http://localhost:3000 now"), None);
        let empty = node("t_1", "登录", "");
        let (_, p) = add(&empty, "https://a.example/x").unwrap();
        assert_eq!(p["patch"]["brief"], "https://a.example/x");
    }
}

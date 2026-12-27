//! ⌘K: find a task by name. Platform-free ranking here; the box itself is `app::palette`.

use std::collections::HashMap;

use crate::store::model::Data;
use crate::views::task::repo;

/// One hit: the task, its title and what tells it from others of the same name: its repository
/// where tasks work in several, and the titles above it (`web · 主任务 › 子任务`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub id: String,
    pub title: String,
    pub path: String,
}

/// What a search finds: the first tasks, and how many more there are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub hits: Vec<Hit>,
    pub more: usize,
}

/// Up to `limit` tasks whose title contains every word of `query` (case-insensitive), titles that
/// start with the query first, then main tasks before children, then tree order. Archived tasks
/// are left out; an empty query lists main tasks.
#[must_use]
pub fn search(data: &Data, query: &str, limit: usize) -> Found {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(u8, usize, (&str, &str))> = Vec::new();
    for (order, n) in data.nodes.iter().enumerate() {
        if n.archived_at.is_some() {
            continue;
        }
        let title = n.title.to_lowercase();
        if words.is_empty() && n.parent_id.is_some() {
            continue;
        }
        if !words.iter().all(|w| title.contains(w)) {
            continue;
        }
        let rank = u8::from(!title.starts_with(&q)) * 2 + u8::from(n.parent_id.is_some());
        scored.push((rank, order, (&n.id, &n.title)));
    }
    scored.sort_by_key(|(rank, order, _)| (*rank, *order));
    let more = scored.len().saturating_sub(limit);
    let places = repo::names(data.top_level());
    let shown = scored.into_iter().take(limit);
    let hits = shown
        .map(|(_, _, (id, title))| hit(data, &places, id, title))
        .collect();
    Found { hits, more }
}

fn hit(data: &Data, places: &HashMap<&str, String>, id: &str, title: &str) -> Hit {
    let mut above = Vec::new();
    let mut cur = data.node(id).and_then(|n| n.parent_id.as_deref());
    while let Some(p) = cur.and_then(|p| data.node(p)).filter(|_| above.len() < 16) {
        above.push(p.title.clone());
        cur = p.parent_id.as_deref();
    }
    above.reverse();
    let above = above.join(" › ");
    let place = places.get(data.root_of(id)).cloned();
    let path = [place, Some(above).filter(|a| !a.is_empty())];
    Hit {
        id: id.to_owned(),
        title: title.to_owned(),
        path: path.into_iter().flatten().collect::<Vec<_>>().join(" · "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::Node;

    fn node(id: &str, parent: Option<&str>, title: &str) -> Node {
        Node {
            id: id.into(),
            title: title.into(),
            parent_id: parent.map(Into::into),
            ..Node::default()
        }
    }

    #[test]
    fn ranks_prefix_and_main_tasks_first_and_shows_the_path() {
        let mut data = Data {
            nodes: vec![
                node("a", None, "重写登录流程"),
                node("b", Some("a"), "登录 加重试"),
                node("c", None, "修 Safari 导出按钮"),
                node("d", None, "Login page"),
            ],
            ..Data::default()
        };
        let ids: Vec<_> = search(&data, "登录", 10)
            .hits
            .into_iter()
            .map(|h| h.id)
            .collect();
        assert_eq!(ids, ["b", "a"], "prefix match first even for a child");
        assert_eq!(search(&data, "登录", 10).hits[0].path, "重写登录流程");
        assert_eq!(search(&data, "LOGIN", 10).hits[0].id, "d");
        assert_eq!(search(&data, "safari 导出", 10).hits[0].id, "c");
        assert_eq!(
            search(&data, "", 10).hits.len(),
            3,
            "empty query: main tasks"
        );
        data.nodes[3].archived_at = Some("2026-12-20T00:00:00Z".into());
        assert_eq!(search(&data, "login", 10), Found::default());
        let one = search(&data, "", 1);
        assert_eq!((one.hits.len(), one.more), (1, 1));
    }

    #[test]
    fn with_several_repositories_a_hit_says_its_own() {
        let in_repo = |n: Node, repo: &str| Node {
            repo: Some(repo.into()),
            ..n
        };
        let data = Data {
            nodes: vec![
                in_repo(node("a", None, "Fix the login"), "north/web"),
                in_repo(node("b", None, "Fix the login"), "south/web"),
                node("c", Some("b"), "Login test"),
            ],
            ..Data::default()
        };
        let hits = search(&data, "login", 10).hits;
        let paths: Vec<_> = hits.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(
            paths,
            ["south/web · Fix the login", "north/web", "south/web"]
        );
    }
}

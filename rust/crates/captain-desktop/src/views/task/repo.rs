//! 换仓库…: Captain picks a new task's repository from its description (⌘N asks for nothing
//! else), so the person must be able to correct it. Before anything ran it is one `task.update`.
//! Once a run made a worktree the daemon keeps the tree where it is, and that is the usual case:
//! a leader or worker starts seconds after the task exists. Then Captain gets the correction as
//! the person's message and makes the task again in the right place.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::menu::calls::Call;
use super::menu::subtree;
use crate::store::model::{Data, Node};
use crate::{t, tf};

/// Where a tree can work.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Place {
    /// The workspace, when it is itself a repository.
    Workspace,
    Repo(String),
    None,
}

impl Place {
    #[must_use]
    pub fn of(n: &Node) -> Self {
        match &n.repo {
            _ if n.no_repo => Self::None,
            Some(r) => Self::Repo(r.clone()),
            None => Self::Workspace,
        }
    }

    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Workspace => t!("工作区", "Workspace").to_owned(),
            // One outside the workspace is a whole path; its folder's name is enough.
            Self::Repo(r) if r.starts_with('/') => r.rsplit('/').next().unwrap_or(r).to_owned(),
            Self::Repo(r) => r.clone(),
            Self::None => t!("不用仓库", "No repo").to_owned(),
        }
    }
}

/// Where a task works: the nearest place named on it or above it.
#[must_use]
pub fn place_in(d: &Data, id: &str) -> Place {
    let mut at = d.node(id);
    while let Some(n) = at {
        let above = n.parent_id.as_deref().and_then(|p| d.node(p));
        if n.repo.is_some() || n.no_repo || above.is_none() {
            return Place::of(n);
        }
        at = above;
    }
    Place::Workspace
}

/// The repository of `id` when it is another one than that of `from`, a task above it.
#[must_use]
pub fn elsewhere(d: &Data, id: &str, from: &str) -> Option<String> {
    let place = place_in(d, id);
    (place != place_in(d, from)).then(|| place.label())
}

/// The parts of `top` whose work is in another repository than that of the task right above them:
/// what they made is not in its folder nor in its diff.
#[must_use]
pub fn apart<'a>(d: &'a Data, top: &str) -> Vec<&'a Node> {
    let named = |n: &&Node| n.repo.is_some() && !n.is_option && n.intent != "cancelled";
    let mut parts: Vec<&Node> = d.nodes.iter().filter(named).collect();
    parts.retain(|n| {
        let above = n.parent_id.as_deref().filter(|_| n.id != top);
        above.is_some_and(|p| d.is_under(p, top) && elsewhere(d, &n.id, p).is_some())
    });
    parts
}

/// Where each of these top-level tasks works, by its id; nothing while all are in one place, which
/// needs no saying. Two folders of the same name are told apart by the one they are in.
#[must_use]
pub fn names<'a>(roots: impl Iterator<Item = &'a Node>) -> HashMap<&'a str, String> {
    let at: Vec<(&str, Place)> = roots.map(|n| (n.id.as_str(), Place::of(n))).collect();
    if at.windows(2).all(|two| two[0].1 == two[1].1) {
        return HashMap::new();
    }
    let mut folders: HashMap<String, HashSet<&Place>> = HashMap::new();
    for (_, place) in &at {
        folders.entry(place.label()).or_default().insert(place);
    }
    let name = |place: &Place| {
        let label = place.label();
        let shared = folders.get(&label).is_some_and(|same| same.len() > 1);
        match place {
            Place::Repo(r) if shared => {
                let above = r.rsplit('/').nth(1).filter(|a| !a.is_empty());
                above.map_or_else(|| label.clone(), |above| format!("{above}/{label}"))
            }
            _ => label,
        }
    };
    at.iter().map(|(id, place)| (*id, name(place))).collect()
}

/// Those of `roots` that only their place tells from another one of the same name.
#[must_use]
pub fn namesakes<'a, S: std::hash::BuildHasher>(
    roots: impl Iterator<Item = &'a Node>,
    names: &HashMap<&'a str, String, S>,
) -> HashSet<&'a str> {
    let mut same: HashMap<&str, Vec<&str>> = HashMap::new();
    for n in roots.filter(|_| !names.is_empty()) {
        same.entry(&n.title).or_default().push(&n.id);
    }
    same.into_values()
        .filter(|ids| ids.iter().any(|id| names.get(id) != names.get(ids[0])))
        .flatten()
        .collect()
}

/// `system.repos`' answer as places. One it cannot read counts as a workspace of repositories.
#[must_use]
pub fn places(v: &Value) -> Vec<Place> {
    let ws = v.get("workspaceIsRepo").and_then(Value::as_bool) == Some(true);
    let names = v.get("repos").and_then(Value::as_array);
    ws.then_some(Place::Workspace)
        .into_iter()
        .chain(
            names
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|r| Place::Repo(r.to_owned())),
        )
        .chain([Place::None])
        .collect()
}

/// With more places than this the dialog has a search box and shows only this many.
pub const SHOWN: usize = 12;

/// The places to show for what is typed, and how many more match.
#[must_use]
pub fn shown<'a>(all: &'a [Place], query: &str) -> (Vec<&'a Place>, usize) {
    let query = query.trim().to_lowercase();
    let hits: Vec<&Place> = all
        .iter()
        .filter(|p| p.label().to_lowercase().contains(&query))
        .collect();
    let more = hits.len().saturating_sub(SHOWN);
    (hits.into_iter().take(SHOWN).collect(), more)
}

/// Did anything run in `n`'s tree? Then its worktree holds it to its repository.
#[must_use]
pub fn started(d: &Data, n: &Node) -> bool {
    let tree = subtree(d, &n.id);
    d.runs
        .values()
        .any(|r| tree.iter().any(|t| r.task_id.as_deref() == Some(&t.id)))
}

/// What a pick does.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Update(Call),
    /// The person's message to Captain, once `pause` went through: the old tree must not pass its
    /// check and land in the wrong repository while Captain makes the new one (Mac mini 12/22).
    Tell {
        pause: Option<Call>,
        text: String,
    },
}

/// `None`: it works there already.
#[must_use]
pub fn change(d: &Data, n: &Node, to: &Place) -> Option<Change> {
    if *to == Place::of(n) {
        return None;
    }
    let name = to.label();
    if started(d, n) {
        let task = format!(
            "[{}](captain://task/{})",
            n.title.replace(['[', ']'], ""),
            n.id
        );
        // Blocked by the person stops its runs, and a passing check no longer finishes it (#663).
        let pause = (!matches!(n.intent.as_str(), "done" | "cancelled" | "blocked")).then(|| {
            Call::new(
                "task.update",
                json!({"id": n.id, "expectVersion": n.version, "patch": {"intent": "blocked"}}),
                "",
            )
        });
        let text = match to {
            Place::None => tf!(
                "{task} 不用仓库：照原样重建一个不用仓库的任务，按原来的方式开始，再把旧的归档。",
                "{task} needs no repo: make the same task again without one, start it the same way, then archive the old one."
            ),
            _ => tf!(
                "{task} 的仓库选错了，应该是 {name}：在那里照原样重建这个任务，按原来的方式开始，再把旧的归档。",
                "{task} is in the wrong repo, it should be {name}: make the same task again there, start it the same way, then archive the old one."
            ),
        };
        return Some(Change::Tell { pause, text });
    }
    let patch = match to {
        Place::Workspace => json!({"repo": null, "noRepo": false}),
        Place::Repo(r) => json!({"repo": r}),
        Place::None => json!({"noRepo": true}),
    };
    Some(Change::Update(Call::new(
        "task.update",
        json!({"id": n.id, "expectVersion": n.version, "patch": patch}),
        tf!("「{}」的仓库：{name}", "Repo of “{}”: {name}", n.title),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::task::fixtures::{get, tree, with_run};

    fn repo(r: &str) -> Place {
        Place::Repo(r.into())
    }

    #[test]
    fn before_a_run_it_is_one_update() {
        let mut d = tree();
        d.nodes[0].repo = Some("web".into());
        let n = get(&d, "t_1").clone();
        assert_eq!(change(&d, &n, &repo("web")), None);
        let Some(Change::Update(c)) = change(&d, &n, &repo("acme/api")) else {
            panic!("an update");
        };
        assert_eq!(c.method, "task.update");
        assert_eq!(
            c.params,
            json!({"id": "t_1", "expectVersion": 3, "patch": {"repo": "acme/api"}})
        );
        let Some(Change::Update(c)) = change(&d, &n, &Place::None) else {
            panic!("an update");
        };
        assert_eq!(c.params["patch"], json!({"noRepo": true}));
    }

    #[test]
    fn after_a_run_anywhere_in_the_tree_captain_is_told() {
        let mut d = tree();
        d.nodes[0].repo = Some("web".into());
        with_run(&mut d, "t_4", "r_1", "opus");
        let Some(Change::Tell { pause, text }) = change(&d, get(&d, "t_1"), &repo("api")) else {
            panic!("a message");
        };
        assert_eq!(
            pause.map(|c| c.params),
            Some(json!({"id": "t_1", "expectVersion": 3, "patch": {"intent": "blocked"}}))
        );
        assert!(
            text.starts_with("[任务t_1](captain://task/t_1) 的仓库选错了，应该是 api："),
            "{text}"
        );
        // A finished task is left as it is.
        d.nodes[0].intent = "done".into();
        let c = change(&d, get(&d, "t_1"), &repo("api"));
        assert!(matches!(c, Some(Change::Tell { pause: None, .. })), "{c:?}");
    }

    #[test]
    fn a_part_in_another_repository_is_told_from_the_rest() {
        let mut d = tree();
        let at = |d: &mut Data, id: &str, repo: &str| {
            let n = d.nodes.iter_mut().find(|n| n.id == id).unwrap();
            n.repo = Some(repo.into());
        };
        at(&mut d, "t_1", "web");
        at(&mut d, "t_2", "/w/api");
        // The same one named again is no other.
        at(&mut d, "t_3", "web");
        assert_eq!(elsewhere(&d, "t_2", "t_1").as_deref(), Some("api"));
        assert_eq!(elsewhere(&d, "t_3", "t_1"), None);
        assert_eq!(elsewhere(&d, "t_2", "t_2"), None);
        let ids = |d: &Data| {
            let parts = apart(d, "t_1").into_iter();
            parts.map(|n| n.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids(&d), ["t_2"]);
        assert!(apart(&d, "t_2").is_empty());
        let n = d.nodes.iter_mut().find(|n| n.id == "t_2").unwrap();
        n.intent = "cancelled".into();
        assert!(ids(&d).is_empty());
    }

    #[test]
    fn a_place_is_named_where_tasks_work_in_several() {
        let at = |id: &str, title: &str, repo: Option<&str>| Node {
            id: id.into(),
            title: title.into(),
            repo: repo.map(Into::into),
            ..Node::default()
        };
        let mut roots = vec![
            at("a", "Fix it", Some("web")),
            at("b", "Fix it", Some("web")),
        ];
        assert!(names(roots.iter()).is_empty());
        roots.push(at("c", "Fix it", Some("/w/north/api")));
        roots.push(at("d", "Fix it", Some("/w/south/api")));
        roots.push(at("e", "Other", None));
        let said = names(roots.iter());
        let said_of = |id: &str| said[id].as_str();
        assert_eq!(
            ["a", "c", "d", "e"].map(said_of),
            ["web", "north/api", "south/api", "工作区"]
        );
        assert_eq!(namesakes(roots.iter(), &said).len(), 4);
        // The same place tells nothing apart.
        let two = [&roots[0], &roots[1], &roots[4]];
        let said = names(two.into_iter());
        assert!(namesakes(two.into_iter(), &said).is_empty());
    }

    #[test]
    fn places_and_search() {
        let all = places(&json!({"workspaceIsRepo": false, "repos": ["acme/api", "web"]}));
        assert_eq!(all, [repo("acme/api"), repo("web"), Place::None]);
        assert_eq!(shown(&all, " API ").0, [&repo("acme/api")]);
        let many: Vec<Place> = (0..30).map(|n| repo(&format!("r{n}"))).collect();
        assert_eq!((shown(&many, "").0.len(), shown(&many, "").1), (SHOWN, 18));
        assert_eq!(
            places(&json!({"workspaceIsRepo": true, "repos": []})),
            [Place::Workspace, Place::None]
        );
    }
}

//! Which of the ready tasks starts first when there are more of them than places. Several rows of a
//! flat plan are often equally long, and only one of them is marked as the critical path: the other
//! long tasks then waited in the tree's order while short ones took the places, and the longest
//! work began last (six pieces for four places, real Claude 12/28).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use captain_core::{Core, TaskDep, TaskIntent, TaskNode, TaskTreeParams, size_minutes};
use captain_protocol::CaptainError;

/// Puts `ready` in the order it starts: the critical path, then what has the most work from its own
/// start to the end of the plan, then by batch and as the tree lists them.
pub(super) fn sort(c: &Core, ready: &mut [TaskNode]) -> Result<(), CaptainError> {
    if ready.len() < 2 {
        return Ok(());
    }
    let tree = c.task_tree(&TaskTreeParams {
        depth: Some(i64::MAX),
        ..TaskTreeParams::default()
    })?;
    let plan = Plan::new(&tree.nodes, &tree.deps);
    let left: HashMap<String, i64> = (ready.iter())
        .map(|n| (n.task.id.clone(), plan.left(&n.task.id)))
        .collect();
    let left = |n: &TaskNode| left.get(&n.task.id).copied().unwrap_or(0);
    ready.sort_by(|a, b| {
        (b.on_critical_path.cmp(&a.on_critical_path))
            .then_with(|| left(b).cmp(&left(a)))
            .then_with(|| by_place(a, b))
    });
    Ok(())
}

fn by_place(a: &TaskNode, b: &TaskNode) -> Ordering {
    (a.wave.unwrap_or(i64::MAX).cmp(&b.wave.unwrap_or(i64::MAX)))
        .then_with(|| a.task.ord.total_cmp(&b.task.ord))
        .then_with(|| a.task.id.cmp(&b.task.id))
}

struct Plan<'a> {
    nodes: HashMap<&'a str, &'a TaskNode>,
    under: HashMap<&'a str, Vec<&'a str>>,
    /// What waits for a task or a part.
    waits: HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> Plan<'a> {
    fn new(nodes: &'a [TaskNode], deps: &'a [TaskDep]) -> Self {
        let nodes: HashMap<&str, &TaskNode> = (nodes.iter())
            .filter(|n| n.task.archived_at.is_none() && n.task.intent != TaskIntent::Cancelled)
            .map(|n| (n.task.id.as_str(), n))
            .collect();
        let mut under: HashMap<&str, Vec<&str>> = HashMap::new();
        for (id, n) in &nodes {
            if let Some(above) = n.task.parent_id.as_deref() {
                under.entry(above).or_default().push(id);
            }
        }
        let mut waits: HashMap<&str, Vec<&str>> = HashMap::new();
        for d in deps {
            waits.entry(&d.blocker_id).or_default().push(&d.blocked_id);
        }
        Self {
            nodes,
            under,
            waits,
        }
    }

    /// Minutes, by the sizes, from the start of this task to the end of the longest row behind it.
    fn left(&self, id: &str) -> i64 {
        self.nodes.get_key_value(id).map_or(0, |(id, _)| {
            self.row(id, &mut HashMap::new(), &mut HashSet::new())
        })
    }

    fn row(
        &self,
        id: &'a str,
        known: &mut HashMap<&'a str, i64>,
        on_the_way: &mut HashSet<&'a str>,
    ) -> i64 {
        if let Some(m) = known.get(id) {
            return *m;
        }
        // Tasks that wait for each other in a circle never start: they add nothing.
        let Some(n) = self.nodes.get(id).filter(|_| on_the_way.insert(id)) else {
            return 0;
        };
        let own = if n.task.intent == TaskIntent::Done {
            0
        } else {
            size_minutes(n.task.size)
        };
        let behind = (self.next(n).into_iter())
            .map(|t| self.row(t, known, on_the_way))
            .max();
        on_the_way.remove(id);
        let all = own + behind.unwrap_or(0);
        known.insert(id, all);
        all
    }

    /// The tasks that a worker does and that wait for this one, or for a part it is in.
    fn next(&self, of: &TaskNode) -> Vec<&'a str> {
        let mut found = Vec::new();
        let mut at = self.nodes.get(of.task.id.as_str());
        while let Some(n) = at {
            for blocked in self.waits.get(n.task.id.as_str()).into_iter().flatten() {
                self.leaves(blocked, &mut found);
            }
            at = n.task.parent_id.as_deref().and_then(|p| self.nodes.get(p));
        }
        found
    }

    fn leaves(&self, id: &'a str, found: &mut Vec<&'a str>) {
        match self.under.get(id) {
            Some(kids) => kids.iter().for_each(|k| self.leaves(k, found)),
            None => found.push(id),
        }
    }
}

#[cfg(test)]
mod tests {
    use captain_core::domains::tasks::AddDepParams;
    use captain_core::{Task, TaskNode};
    use serde_json::json;

    use super::sort;
    use crate::store::Store;
    use crate::testkit::{create, runtime_at, store};

    fn add(store: &Store, above: &Task, title: &str, size: &str) -> Task {
        create(
            store,
            json!({"title": title, "parentId": above.id, "size": size}),
        )
    }

    fn wait(store: &Store, first: &Task, then: &Task) {
        let p = json!({"blockerId": first.id, "blockedId": then.id});
        let p: AddDepParams = serde_json::from_value(p).unwrap();
        store
            .command_as("user", |c, ctx| c.task_add_dep(ctx, &p))
            .unwrap();
    }

    fn order(store: &Store) -> Vec<String> {
        let sorted = store.query(|c| {
            let mut ready: Vec<TaskNode> = (c.task_nodes_live()?.values())
                .filter(|n| n.ready && n.child_count == 0)
                .cloned()
                .collect();
            sort(c, &mut ready)?;
            Ok::<_, captain_protocol::CaptainError>(ready)
        });
        (sorted.unwrap().into_iter())
            .map(|n| n.task.title)
            .collect()
    }

    #[test]
    fn of_several_equally_long_rows_none_waits_for_a_short_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&runtime_at(dir.path()));
        let root = create(&store, json!({"title": "root"}));
        for (title, size) in [
            ("scan", "L"),
            ("same", "M"),
            ("view", "L"),
            ("pick", "M"),
            ("move", "L"),
            ("undo", "L"),
        ] {
            add(&store, &root, title, size);
        }
        assert_eq!(
            order(&store),
            ["scan", "view", "move", "undo", "same", "pick"]
        );
    }

    #[test]
    fn what_waits_for_a_task_or_its_part_counts_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&runtime_at(dir.path()));
        let root = create(&store, json!({"title": "root"}));
        let long = add(&store, &root, "long", "L");
        let next = add(&store, &root, "after long", "L");
        wait(&store, &long, &next);
        add(&store, &root, "alone", "M");
        let part = add(&store, &root, "part", "M");
        add(&store, &part, "small", "S");
        let whole = add(&store, &root, "for the part", "M");
        add(&store, &whole, "uses it", "L");
        wait(&store, &part, &whole);
        assert_eq!(order(&store), ["long", "small", "alone"]);
    }
}

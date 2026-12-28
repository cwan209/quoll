//! Main tasks the person is done with because they were cancelled: they go to the archive by
//! themselves (Luke 12/28).

use crate::error::OrInternal as _;
use crate::sql::query;
use crate::{Core, Result};

impl Core {
    /// The main tasks cancelled at `until` or before that nothing holds back: no agent runs in the
    /// tree, no card of it waits for the person, and nobody took it out of the archive since. Whoever
    /// did that wants it in the list, cancelled or not.
    pub fn cancelled_until(&self, until: &str) -> Result<Vec<String>> {
        query(
            &self.conn,
            "SELECT t.id FROM tasks t
             JOIN events e ON e.seq = (
               SELECT max(seq) FROM events
               WHERE entity = 'task' AND entity_id = t.id AND type = 'task.updated'
                 AND json_extract(payload, '$.after.intent') = 'cancelled')
             WHERE t.parent_id IS NULL AND t.archived_at IS NULL AND t.intent = 'cancelled'
               AND e.ts <= ?1
               AND NOT EXISTS (
                 SELECT 1 FROM events u
                 WHERE u.entity = 'task' AND u.entity_id = t.id AND u.type = 'task.unarchived'
                   AND u.seq > e.seq)
               AND NOT EXISTS (
                 WITH RECURSIVE tree(id) AS (
                   SELECT t.id UNION SELECT k.id FROM tasks k JOIN tree ON k.parent_id = tree.id)
                 SELECT 1 FROM tree WHERE
                   EXISTS (SELECT 1 FROM asks a WHERE a.task_id = tree.id
                             AND a.state = 'open' AND a.route_to = 'user')
                   OR EXISTS (SELECT 1 FROM runs r WHERE r.task_id = tree.id
                             AND r.ended_at IS NULL))
             ORDER BY t.id",
            &[&until],
            |r| r.get(0).or_internal(),
        )
    }
}

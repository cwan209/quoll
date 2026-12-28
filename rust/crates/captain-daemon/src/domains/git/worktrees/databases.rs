//! A database server on the person's machine is one for all checkouts: a migration that an agent
//! runs in its worktree changes the database the person works with, for code that is not merged
//! (12/28). Which one a project uses is its own setting, so all Quoll can do is say so.

use std::path::Path;

use super::Worktrees;

const SIGNS: [&str; 9] = [
    ":(glob)**/db/migrate/*",
    ":(glob)**/db/migration/*",
    ":(glob)**/migrations/*",
    ":(glob)**/schema.prisma",
    ":(glob)**/alembic.ini",
    ":(glob)**/drizzle.config.*",
    ":(glob)**/knexfile.*",
    ":(glob)**/*changelog*.xml",
    ":(glob)**/flyway.*",
];

const TOLD: &str = "A database server on this machine is the person's, and holds the data they work with. Do not migrate, reset, seed or drop a database that was there before you: your code is not merged, and theirs would no longer fit. Where you need one, make your own with a name of its own and point the project at it through its environment variables, without committing that. Remove it when you are done. The project's test database is yours to use.";

impl Worktrees {
    pub(super) async fn about_databases(&self, path: &Path) -> Option<String> {
        let args: Vec<&str> = ["ls-files", "--"].into_iter().chain(SIGNS).collect();
        let found = self.g(path, &args).await.ok()?;
        (self.is_owned(path) && !found.trim().is_empty()).then(|| TOLD.to_owned())
    }
}

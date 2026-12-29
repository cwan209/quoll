//! `mvn install` puts what it built into `~/.m2`, under a name that every checkout of the project
//! shares. After a task's agent ran it, the person's own `mvn -pl app test` or `spring-boot:run` took
//! the task's unmerged code, and so did the checks of other tasks (exploratory test with real Maven,
//! 12/28). A worktree installs into a repository of its own now, and reads the person's behind it.
//! Maven before 3.9 knows neither the variable nor the option, and works as it did.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::Worktrees;
use super::compose::COMPOSE_PROJECT;
use super::named_tokens::without_tokens;
use super::node_version::{PATH, path_with_node};
use super::tmux::TMUX;

const ARGS: &str = "MAVEN_ARGS";
const REPO: &str = "maven.repo.local";

/// The person's local repository: where their settings say, or the usual place.
fn repository(settings: &str, home: &Path) -> Option<PathBuf> {
    // Maven's own example of the setting is a comment.
    let mut live = String::new();
    let mut rest = settings;
    while let Some((before, comment)) = rest.split_once("<!--") {
        live.push_str(before);
        rest = comment.split_once("-->").map_or("", |(_, after)| after);
    }
    live.push_str(rest);
    let named = live
        .split_once("<localRepository>")
        .and_then(|(_, r)| r.split_once("</localRepository>"))
        .map(|(at, _)| at.trim().replace("${user.home}", &home.to_string_lossy()));
    let at = named.map_or_else(|| home.join(".m2/repository"), PathBuf::from);
    (at.is_absolute() && !at.to_string_lossy().contains("${")).then_some(at)
}

/// `MAVEN_ARGS` with `own` as the local repository, in front of the person's.
fn with_own(own: &Path, env: &BTreeMap<String, String>) -> Option<String> {
    let home = PathBuf::from(env.get("HOME")?);
    let theirs = env.get(ARGS).map_or("", String::as_str).trim();
    let options = env.get("MAVEN_OPTS").map_or("", String::as_str);
    if theirs.contains(REPO) || options.contains(REPO) {
        return None;
    }
    let settings = std::fs::read_to_string(home.join(".m2/settings.xml")).unwrap_or_default();
    let person = repository(&settings, &home)?;
    let (own, person) = (own.to_str()?, person.to_str()?);
    // Maven's script splits the variable at spaces, and no quotes help.
    if own.contains(char::is_whitespace) || person.contains(char::is_whitespace) {
        return None;
    }
    let args = format!("{theirs} -D{REPO}={own} -D{REPO}.tail={person}");
    Some(args.trim().to_owned())
}

impl Worktrees {
    /// Beside the worktrees and not in the worktree, where git would see it.
    fn maven_place(&self, path: &Path) -> Option<PathBuf> {
        let name = path.file_name().filter(|_| self.is_owned(path))?;
        Some(self.d.worktrees_dir.with_file_name("maven").join(name))
    }

    async fn own_maven(&self, path: &Path, env: &BTreeMap<String, String>) -> Option<String> {
        let own = self.maven_place(path)?;
        let poms = self
            .g(path, &["ls-files", "--", ":(glob)**/pom.xml"])
            .await
            .ok()?;
        let config = std::fs::read_to_string(path.join(".mvn/maven.config")).unwrap_or_default();
        if poms.trim().is_empty() || config.contains(REPO) {
            return None;
        }
        with_own(&own, env)
    }

    /// What whoever works in the worktree at `path` needs in its environment, so that tools which
    /// keep things outside the project's folder keep them apart from the person's, and the `PATH` with
    /// the Node its repository asks for.
    pub async fn own_places(
        &self,
        path: &Path,
        env: &BTreeMap<String, String>,
    ) -> Vec<(String, String)> {
        let compose = self.compose_project(path);
        let maven = self.own_maven(path, env).await;
        let node = path_with_node(path, env);
        let tmux = self.own_tmux(path);
        let named = [
            (COMPOSE_PROJECT, compose),
            (ARGS, maven),
            (PATH, node),
            (TMUX, tmux),
        ];
        let set = |(k, v): (&str, Option<String>)| Some((k.to_owned(), v?));
        let named = named.into_iter().filter_map(set);
        named.chain(without_tokens(path, env)).collect()
    }

    /// What an agent is told of `places`.
    pub async fn about_places(&self, path: &Path, places: &[(String, String)]) -> Vec<String> {
        let mut told = Vec::from_iter(self.about_compose(path).await);
        if places.iter().any(|(k, _)| k == ARGS) {
            told.push(format!("{ARGS} is set so that `mvn install` keeps what it builds to this worktree and leaves the person's `~/.m2` as it is: leave it set. Modules that you changed are found by `mvn -pl <module>` only with `-am`, or after `mvn install` here."));
        }
        told.extend(self.about_databases(path).await);
        told
    }

    /// Goes with its worktree.
    pub(super) fn drop_maven(&self, path: &Path) {
        let Some(at) = self.maven_place(path).filter(|p| p.is_dir()) else {
            return;
        };
        if let Err(e) = crate::files::remove_tree(&at) {
            tracing::warn!(at = %at.display(), error = %e, "a worktree's Maven repository is still there");
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use super::super::tests::fx;
    use super::*;
    use crate::testkit::{commit_file, create};

    #[test]
    fn the_persons_repository_is_where_their_settings_say() {
        let home = Path::new("/Users/p");
        let at = |s: &str| repository(s, home).map(|p| p.display().to_string());
        let usual = Some("/Users/p/.m2/repository".to_owned());
        assert_eq!(at(""), usual);
        let example = "<settings><!-- <localRepository>/path/to</localRepository> --></settings>";
        assert_eq!(at(example), usual);
        let set = "<localRepository> ${user.home}/m </localRepository>";
        assert_eq!(at(set).as_deref(), Some("/Users/p/m"));
        assert_eq!(
            at("<localRepository>${env.M2}</localRepository>"),
            None,
            "nobody can tell"
        );
    }

    #[test]
    fn what_the_person_set_stays() {
        let env = |pairs: &[(&str, &str)]| {
            let all = pairs.iter().chain(&[("HOME", "/h")]);
            all.map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
        };
        let own = Path::new("/q/maven/t_1");
        let ours = "-Dmaven.repo.local=/q/maven/t_1 -Dmaven.repo.local.tail=/h/.m2/repository";
        assert_eq!(with_own(own, &env(&[])).as_deref(), Some(ours));
        let both = with_own(own, &env(&[(ARGS, "-T4")])).unwrap();
        assert_eq!(both, format!("-T4 {ours}"));
        assert_eq!(
            with_own(own, &env(&[(ARGS, "-Dmaven.repo.local=/x")])),
            None
        );
        assert_eq!(with_own(Path::new("/q q/t_1"), &env(&[])), None);
    }

    #[tokio::test]
    async fn only_a_maven_project_gets_one_and_it_goes_with_the_worktree() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        let env = BTreeMap::from([("HOME".to_owned(), "/h".to_owned())]);
        let t = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        assert_eq!(f.wt.own_maven(Path::new(&w.path), &env).await, None);

        commit_file(&ws, "pom.xml", "<project/>\n");
        let t = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        let p = Path::new(&w.path);
        assert!(f.wt.own_maven(p, &env).await.is_some());
        assert_eq!(f.wt.own_maven(&ws, &env).await, None);
        let at = f.wt.maven_place(p).unwrap();
        std::fs::create_dir_all(at.join("acme")).unwrap();
        f.wt.remove(p, true).await.unwrap();
        assert!(!at.exists());
    }
}

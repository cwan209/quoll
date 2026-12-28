//! Servers that belong to the machine, not to who happened to start them. The first `gradle` in any
//! folder starts Gradle's daemon, and every later build of every project uses it: the person's, and
//! those of other tasks. It carries the mark of the run that started it, was ended with that run, and
//! took a build of another task with it ("Gradle build daemon disappeared unexpectedly", exploratory
//! test with real Gradle, 12/28). These end by themselves, most of them after some idle hours.

use std::collections::{HashMap, HashSet};

use super::left_behind::above;
use super::proc_tree::ProcRow;

/// Main classes, run by `java`.
const JAVA: [&str; 3] = [
    "org.gradle.launcher.daemon.bootstrap.GradleDaemon",
    "org.jetbrains.kotlin.daemon.KotlinCompileDaemon",
    "org.mvndaemon.mvnd.common.MavenDaemon",
];

/// Programs that are such a server whatever their arguments: the agent that remembers the
/// passphrase of the person's key, the machine that Docker runs in, file watching.
const PROGRAMS: [&str; 5] = ["gpg-agent", "colima", "limactl", "watchman", "VBCSCompiler"];

/// Whether `command` is one. By the program, not by any word in it: an agent's command line holds
/// everything it was told.
fn is_shared(command: &str) -> bool {
    // How ssh names the connection that later ones to the same host go through.
    if command.starts_with("ssh: ") && command.ends_with("[mux]") {
        return true;
    }
    let mut words = command.split_whitespace();
    let program = words.next().unwrap_or_default();
    let name = program.rsplit('/').next().unwrap_or_default();
    let mut words = words.peekable();
    match name {
        "java" => words.any(|w| JAVA.contains(&w)),
        // Its server runs without an argument; with some it is a compiler at work.
        "sccache" => words.peek().is_none(),
        "adb" => words.any(|w| w == "fork-server"),
        "dotnet" => words.any(|w| {
            w.ends_with("/VBCSCompiler.dll") || w.to_ascii_lowercase().ends_with("nodereuse:true")
        }),
        name => PROGRAMS.contains(&name),
    }
}

/// Those of `pids` that are a shared server or run below one: a compiler that it keeps for the
/// next build.
pub fn among(
    rows: &[ProcRow],
    pids: &[i32],
    commands: impl Fn(&[i32]) -> HashMap<i32, String>,
) -> HashSet<i32> {
    let lines: Vec<(i32, HashSet<i32>)> = pids.iter().map(|p| (*p, above(rows, *p))).collect();
    let mut asked: Vec<i32> = lines.iter().flat_map(|(_, up)| up.clone()).collect();
    asked.sort_unstable();
    asked.dedup();
    let commands = commands(&asked);
    let shared = |p: &i32| commands.get(p).is_some_and(|c| is_shared(c));
    lines
        .into_iter()
        .filter(|(_, up)| up.iter().any(shared))
        .map(|(pid, _)| pid)
        .collect()
}

/// The command lines of `pids`. Blocking.
pub fn command_lines(pids: &[i32]) -> HashMap<i32, String> {
    let list: Vec<String> = pids.iter().map(ToString::to_string).collect();
    let out = std::process::Command::new("ps")
        .args(["-ww", "-o", "pid=,args=", "-p", &list.join(",")])
        .env("LC_ALL", "C")
        .output();
    let Ok(out) = out else {
        return HashMap::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let (pid, args) = l.trim().split_once(char::is_whitespace)?;
            Some((pid.parse().ok()?, args.trim().to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_known_by_its_program_and_not_by_what_is_said_of_it() {
        let gradle = "org.gradle.launcher.daemon.bootstrap.GradleDaemon 8.14.3";
        for shared in [
            &format!("/usr/lib/jvm/java-21/bin/java -Xmx512m -cp /g/lib/x.jar {gradle}"),
            "java -cp /k.jar org.jetbrains.kotlin.daemon.KotlinCompileDaemon --daemon-x",
            "/sdk/platform-tools/adb -L tcp:5037 fork-server server --reply-fd 4",
            "/opt/homebrew/bin/sccache",
            "gpg-agent --homedir /h/.gnupg --use-standard-socket --daemon",
            "ssh: /h/.ssh/git@github.com:22 [mux]",
            "/usr/share/dotnet/dotnet /sdk/MSBuild.dll /nodemode:1 /nodeReuse:true",
        ] {
            assert!(is_shared(shared), "{shared}");
        }
        for own in [
            &format!("claude --append-system-prompt java {gradle} gpg-agent"),
            "java -jar app.jar",
            "/usr/bin/sccache rustc x.rs",
            "adb logcat",
            "node server.js",
            "ssh host -N",
            "dotnet run",
            "",
        ] {
            assert!(!is_shared(own), "{own}");
        }
    }

    #[test]
    fn what_it_keeps_ready_stays_with_it() {
        let row = |pid, ppid| ProcRow {
            pid,
            ppid,
            pgid: pid,
            start: "s".into(),
        };
        // An agent (10) with a server (11); sccache (20) with a compiler (21), which nobody asked of.
        let rows = [row(10, 1), row(11, 10), row(20, 1), row(21, 20)];
        let commands = |asked: &[i32]| {
            let of = |p: &i32| if *p == 20 { "/bin/sccache" } else { "node x" };
            asked.iter().map(|p| (*p, of(p).to_owned())).collect()
        };
        assert_eq!(among(&rows, &[10, 11, 21], commands), HashSet::from([21]));
    }
}

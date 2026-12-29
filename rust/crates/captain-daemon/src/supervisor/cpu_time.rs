//! How much processor time processes have used, to tell a command that works from one that hangs.

use std::collections::HashMap;
use std::time::Duration;

struct Row {
    pid: i32,
    parent: i32,
    used: Duration,
}

/// `[[dd-]hh:]mm:ss[.cc]`: Linux writes whole seconds, macOS minutes and hundredths.
fn parse_time(s: &str) -> Option<Duration> {
    let (days, clock) = s.split_once('-').unwrap_or(("0", s));
    let (clock, part) = clock.split_once('.').unwrap_or((clock, "0"));
    let mut secs = 0_u64;
    for n in clock.split(':') {
        secs = secs.checked_mul(60)?.checked_add(n.parse().ok()?)?;
    }
    let days = days.parse::<u64>().ok()?.checked_mul(24 * 3600)?;
    let hundredths = part.parse::<u64>().ok()?;
    Some(Duration::from_secs(secs.checked_add(days)?) + Duration::from_millis(hundredths * 10))
}

/// Whether a process below `root` is a `sleep`: a shell loop starts one between two looks.
fn sleeps_in(stdout: &str, root: i32) -> bool {
    let row = |line: &str| {
        let mut it = line.split_whitespace();
        let (pid, parent) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?);
        // macOS writes the whole path.
        let name = it.next()?.rsplit('/').next()? == "sleep";
        let used = Duration::ZERO;
        Some((Row { pid, parent, used }, name))
    };
    let (rows, sleep): (Vec<Row>, Vec<bool>) = stdout.lines().filter_map(row).unzip();
    let below = descendants(&rows, root);
    let mut all = rows.iter().zip(sleep);
    all.any(|(r, sleep)| sleep && below.contains_key(&r.pid))
}

fn parse(stdout: &str) -> Vec<Row> {
    let row = |line: &str| {
        let mut it = line.split_whitespace();
        Some(Row {
            pid: it.next()?.parse().ok()?,
            parent: it.next()?.parse().ok()?,
            used: parse_time(it.next()?)?,
        })
    };
    stdout.lines().filter_map(row).collect()
}

fn descendants(rows: &[Row], root: i32) -> HashMap<i32, Duration> {
    let mut found = HashMap::new();
    let mut next = vec![root];
    while let Some(parent) = next.pop() {
        for r in rows.iter().filter(|r| r.parent == parent && r.pid != root) {
            if found.insert(r.pid, r.used).is_none() {
                next.push(r.pid);
            }
        }
    }
    found
}

fn ps(columns: &str) -> std::io::Result<String> {
    let out = std::process::Command::new("ps")
        .args(["-A", "-o", columns])
        .env("LC_ALL", "C")
        .output()?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!("ps exited {}", out.status)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The processor time of every process below `root`, by pid. Blocking.
pub fn below(root: i32) -> std::io::Result<HashMap<i32, Duration>> {
    Ok(descendants(&parse(&ps("pid=,ppid=,time=")?), root))
}

/// Whether anything below `root` sleeps right now. Blocking.
pub fn sleeps_below(root: i32) -> std::io::Result<bool> {
    Ok(sleeps_in(&ps("pid=,ppid=,comm=")?, root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_time_of_both_systems() {
        assert_eq!(parse_time("00:01:05"), Some(Duration::from_secs(65)));
        assert_eq!(
            parse_time("1-02:00:00"),
            Some(Duration::from_secs(26 * 3600))
        );
        assert_eq!(
            parse_time("75:03.21"),
            Some(Duration::from_millis(4_503_210))
        );
        assert_eq!(parse_time("-"), None);
    }

    #[test]
    fn only_what_the_agent_started_counts() {
        let rows = parse("10 1 0:09.00\n11 10 0:01.00\n12 11 0:02.50\n13 1 9:00.00\n");
        let found = descendants(&rows, 10);
        assert_eq!(found.len(), 2);
        assert_eq!(found[&12], Duration::from_millis(2500));
    }

    #[test]
    fn a_loop_of_the_agent_sleeps_and_not_one_of_another() {
        let ps = "10 1 claude\n11 10 /bin/zsh\n12 11 /bin/sleep\n20 1 zsh\n21 20 make\n";
        assert!(sleeps_in(ps, 10));
        assert!(!sleeps_in(ps, 20));
    }

    #[test]
    fn a_child_that_sleeps_is_found() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let mine = i32::try_from(std::process::id()).unwrap();
        let found = below(mine).unwrap();
        let sleeps = sleeps_below(mine).unwrap();
        let pid = i32::try_from(child.id()).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(found.get(&pid), Some(&Duration::ZERO));
        assert!(sleeps);
    }
}

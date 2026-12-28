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

/// The processor time of every process below `root`, by pid. Blocking.
pub fn below(root: i32) -> std::io::Result<HashMap<i32, Duration>> {
    let out = std::process::Command::new("ps")
        .args(["-A", "-o", "pid=,ppid=,time="])
        .env("LC_ALL", "C")
        .output()?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!("ps exited {}", out.status)));
    }
    Ok(descendants(
        &parse(&String::from_utf8_lossy(&out.stdout)),
        root,
    ))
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
    fn a_child_that_sleeps_is_found() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let mine = i32::try_from(std::process::id()).unwrap();
        let found = below(mine).unwrap();
        let pid = i32::try_from(child.id()).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(found.get(&pid), Some(&Duration::ZERO));
    }
}

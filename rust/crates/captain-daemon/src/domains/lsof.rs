//! Asking `lsof` which programs hold what, such as a port.

use std::path::Path;
use std::time::Duration;

use super::proc::{self, Output, Spec};

const TIMEOUT: Duration = Duration::from_secs(5);

/// What it printed; nothing where there is no `lsof`.
pub async fn lsof(args: &[&str]) -> String {
    ask(args).await.stdout
}

/// [`lsof`] for a question that always has an answer: `None` when it could not look, or not at all
/// of it.
pub async fn lsof_whole(args: &[&str]) -> Option<String> {
    let out = ask(args).await;
    (!out.timed_out && !out.stdout.is_empty()).then_some(out.stdout)
}

async fn ask(args: &[&str]) -> Output {
    // Its folder may be missing on the PATH of a daemon that macOS started.
    let mac = "/usr/sbin/lsof";
    let program = if Path::new(mac).exists() { mac } else { "lsof" };
    let mut all = vec!["-nP".to_owned()];
    all.extend(args.iter().map(|a| (*a).to_owned()));
    // It exits with 1 when one of several things asked for is not there.
    let out = proc::run(Spec {
        program,
        args: all,
        env: proc::host_env(),
        timeout: TIMEOUT,
        ..Spec::default()
    });
    out.await
}

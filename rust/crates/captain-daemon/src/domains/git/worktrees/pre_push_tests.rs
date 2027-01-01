use super::*;

fn write(path: &Path, mode: u32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "#!/bin/sh\nmake test\n").unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn only_a_hook_git_would_run_counts() {
    let dir = tempfile::tempdir().unwrap();
    let own = dir.path().join("hooks");
    assert_eq!(hook_in(&own), None);
    write(&own.join(HOOK), 0o644);
    assert_eq!(hook_in(&own), None, "not executable");
    write(&own.join(HOOK), 0o755);
    assert_eq!(hook_in(&own), Some(own.join(HOOK)));

    let husky = dir.path().join(".husky/_");
    write(&husky.join(HOOK), 0o755);
    assert_eq!(hook_in(&husky), None, "husky's own wrapper");
    write(&dir.path().join(".husky").join(HOOK), 0o644);
    assert_eq!(hook_in(&husky), Some(husky.join(HOOK)));
}

#[test]
fn the_end_of_a_long_text_in_whole_lines() {
    let out = |text: String| Output {
        code: 1,
        stdout: String::new(),
        stderr: text,
        timed_out: false,
        left_running: false,
    };
    assert_eq!(said(&out("Ask first.\n".into())), "Ask first.");
    let coloured = "\u{1b}[38;2;56;56;56m────\u{1b}[m\n✗ 1 failed \u{1b}[";
    assert_eq!(said(&out(coloured.into())), "────\n✗ 1 failed");
    let long = said(&out(format!("{}the reason", "测试 ok\n".repeat(900))));
    assert!(long.len() <= TAIL && long.starts_with("测试 ok\n") && long.ends_with("the reason"));
}

use std::fs;

use super::*;

/// Written `ago` seconds ago.
fn put(path: &Path, bytes: &[u8], ago: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
    let at = SystemTime::now() - Duration::from_secs(ago);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(at).unwrap();
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut head = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    head.extend(width.to_be_bytes());
    head.extend(height.to_be_bytes());
    head
}

fn names(found: &[PathBuf]) -> Vec<&str> {
    found
        .iter()
        .map(|p| p.file_name().unwrap().to_str().unwrap())
        .collect()
}

#[test]
fn the_page_as_it_loads_comes_before_a_later_look_at_it() {
    let home = tempfile::tempdir().unwrap();
    let shots = home.path().join("artifacts/browser/shots");
    let put = |name: &str, bytes: &[u8], ago| put(&shots.join(name), bytes, ago);
    put("r_1/b_1-1280x900-1-old.png", b"", 90);
    put("r_1/b_1-1280x900-1-new.png", b"", 60);
    put("r_1/b_1-1280x900-2-new.png", b"", 59);
    put("r_1/b_1-390x844-1-new.png", b"", 58);
    let of = |runs: &[&str], since| {
        let runs: Vec<String> = runs.iter().map(|r| (*r).to_owned()).collect();
        pictures(home.path(), &runs, since)
    };
    assert_eq!(names(&of(&["r_1"], UNIX_EPOCH)), ["b_1-1280x900-1-new.png"]);
    put("r_2/b_2-2026-12-31T22-00-00-000Z.png", &png(1280, 900), 30);
    put("r_2/b_2-2026-12-31T22-01-00-000Z.png", &png(390, 844), 20);
    put("r_2/b_2-2026-12-31T22-02-00-000Z.png", b"cut", 10);
    let both = ["b_1-1280x900-1-new.png", "b_2-2026-12-31T22-00-00-000Z.png"];
    assert_eq!(names(&of(&["r_1", "r_2", "r_none"], UNIX_EPOCH)), both);
    // Done again after 40 seconds ago: what was shown then is no news.
    let since = SystemTime::now() - Duration::from_secs(40);
    assert_eq!(names(&of(&["r_1", "r_2"], since)), both[1..]);
}

#[test]
fn the_last_picture_kept_as_proof_is_found() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("artifacts/browser");
    let put = |name: &str, bytes: &[u8], ago| put(&dir.join(name), bytes, ago);
    put("t_1/b_1-2026-12-31T22-00-00-000Z.png", &png(1280, 900), 60);
    put("t_2/b_2-2026-12-31T22-01-00-000Z.png", &png(1280, 900), 50);
    put("t_2/b_2-2026-12-31T22-02-00-000Z.png", &png(390, 844), 40);
    put(
        "t_other/b_3-2026-12-31T22-03-00-000Z.png",
        &png(1280, 900),
        30,
    );
    let tasks = ["t_1".to_owned(), "t_2".to_owned(), "t_none".to_owned()];
    let found = proof(home.path(), &tasks, UNIX_EPOCH);
    assert_eq!(
        names(found.as_slice()),
        ["b_2-2026-12-31T22-01-00-000Z.png"]
    );
    let since = SystemTime::now() - Duration::from_secs(45);
    assert_eq!(proof(home.path(), &tasks, since), None);
}

#[test]
fn what_a_person_opens_is_named_and_not_code_or_what_a_product_ships() {
    let dir = tempfile::tempdir().unwrap();
    let all = [
        "src/app.js",
        "public/logo.png",
        "tests/page.html",
        ".cache/x.pdf",
        "REPORT.md",
        "out/demo.mp4",
        "plan.pdf",
        "chart.png",
    ];
    for name in all {
        put(&dir.path().join(name), b"x", 60);
    }
    let mut listed: Vec<String> = all.iter().map(|n| (*n).to_owned()).collect();
    listed.push("gone.pdf".into());
    let found = to_show(dir.path(), &listed, UNIX_EPOCH);
    assert_eq!(names(&found), ["demo.mp4", "plan.pdf", "REPORT.md"]);
    assert!(to_show(dir.path(), &listed, SystemTime::now()).is_empty());
}

#[test]
fn nothing_to_look_at_adds_nothing() {
    assert_eq!(words(None, &[], &[], Some(Path::new("/w"))), "");
    let text = words(
        Some(&"/p/b.png".into()),
        &["/s/a.png".into()],
        &["/w/a.pdf".into()],
        Some(Path::new("/w")),
    );
    assert!(
        text.contains("not missing): /s/a.png\n- file: /w/a.pdf\n"),
        "{text}"
    );
    assert!(text.find("/p/b.png") < text.find("/s/a.png"), "{text}");
    assert!(text.ends_with("from: /w"), "{text}");
}

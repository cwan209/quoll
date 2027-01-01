//! How Captain sizes new work, as a skill file the person edits (Luke 12/16: "write it as a skill,
//! do it with a prompt"), not rules in code. The daemon writes this default once and never
//! overwrites a file the person changed. Captain's instructions carry the file's text, and a
//! session is handed an edited version with the person's next message (`prompt_rev`). A file still byte-for-byte an earlier default is nobody's edit, so it is
//! brought up to date: otherwise a rule added later (the person's run-or-plan word, 12/19) never
//! reaches an install made before it.

use std::path::{Path, PathBuf};

pub const TASK_SIZING_SKILL: &str = include_str!("task_sizing.md");

/// SHA-256 of every default this file shipped before, TS included (git history of
/// `packages/daemon/src/domains/captain/skills.ts`). Add the current one here when you change it.
const EARLIER_DEFAULTS: &[&str] = &[
    "9f3ebad4df893c39e6bd2ed9bf808ab4d9302a0302f1dc7131af482acab1948f",
    "a75d12d8a461ef81e13174adf60798ca3b50aa56410de850e6d8bfaaf5413de4",
    "59394ec2c266f36a59f517aa8ac7c97f4a9a0ca8219f0501d092068b23029c9e",
    "7a7f3da673d251cab19c3442b48b24fa3d14add4a3ffeb29d83ab0f9b2c457f4",
    "aa44d7a37f6aa1dd63cb8169f852af145f6b8b3f46856eb8982ec57bb064b712",
    "bd34b2d3edbaa773cb2232f2bc5427ab77ba37995a5a3e883710eea5f9c0db7f",
    "3a5b3eeeaf0e09a66b15c0b343a89662c24c67ac3ee83a0abfddec297005ec80",
    "cfe4c9a8791469bb2051806b661ddbd3c497c605b6597c16e9bfb4a2c2183036",
    "98239d481cbe6c3fbc695d1f7ceaaa4e500699396e415bc8b840108ebd675003",
    "4ed09e84752897fa8ce837922a07cd137d41200df94b1b326c8a3ea28c9a958e",
    "297c3e46d40b0031a2b5ad64eda9cbe632593455183d9062db6588a8cff6bfcc",
    "2b079d0bda414bcb67ba95f0abc442d970b7d659f5b2b719d7e9d38a40cb59e7",
    "321428e5d8bcb0b762ba547d3631d792f52a281864f01d5e7adc6718146855c2",
    "32391f485abee0b518a044d9af5f367e8e0388bf967ed8a8cfd6aa1ceafe3e03",
    "3b0275e4818b2fa88f23a854ddc928aa6ea1c2f8f2d36a3bbfae20bfcf7a4bed",
    "55b357a14390ece821654e6a19ecd13b833e12b813ebe7708bc2e9b671c82c43",
    "7a96cb0be2f80da13a1d876e1bd9b712313a4141ec7ae6a8784ecd9cb98b9fbd",
    "82a4c98f213ed7388b2c546b6a6f3c1957c1eb1ed232f042bac09dfd97233e43",
    "908f408e0db4a7a24fab45d8a2581406be4c95f5bf71b47c96191fcd4095788a",
    "a1cbaf24400df99fefca1af336c72eff059154ceeb41327ad1daf8648adbd282",
    "b5c1adf838fa63312bc054e0303cbdf4f10e83c1d071d7a9d711ec526284f8f9",
    "c0da9f3bafe96f83cb0d9b71c598893516c1827343455cc55d3ad67efe422b26",
    "d7cd14070e77d88eedc0d83e187745e6e44d75a861c5bf377738ac89deb655f4",
    "db2c95e0fa673c81f4aa9aed1d147b5e0fef74157d21e2c211d3983fe95de0e3",
    "486bdb64faaa3f1a2a214ae4b1d8534b5813c25024163e2373991116014f156c",
    "3570c5d0941b64e32dafea831d43c83b53d1aaeb49623463a08c135970eb8f28",
    "3125a473bb1ba18b91a5ec08c5b1e06a58444b14d52294c2cce4cebe0db55caa",
    "339cab20b43f7be4cff035d4a70d711bd9d894e2786a3ab134a079ad2457ea2f",
    "3c2ab85a3c93fa594ea76228aaa8033bec8de3bba9826c348a16bf72d25bc849",
    "407780f7f1602eb896eb19cf4f65229febbb7834c31750555145cd06e63f35bf",
    "1023e6cec2d824a6785182130dd264750aa0ac91446919a7d66d993da671f5a9",
    "36f21090e4ee71db1b1c9b825dd3f2836fb0eefc7ff07806898d04b61ced3c56",
    "b9b18a3ddaa57b16a1d97e12538f62ef01c7ca517318bad6a3faf34bd72bf7b4",
    "52f8d9ddd99c9876ae03e00f5a95423ece9a115d9cd2c70a9310dc002ab6252d",
    "81e7b2284298bfd69d3f649939b38d0a9004bab9199c197712a892dea60febda",
    "3825e0949f4c3c8c99ec84758d0181f222b14fc8ec5f2cc30a21f85e85fd3360",
    "4eb1167e66ca129e139ef4fb1ce818e4fcf2b7461c20fdbaa7401847de76730f",
    "9119d2e4a3f4fd3514e6c73a081825f998110cd1e7fdd0e4c959d29ff7b56691",
    "83b08ebc0dd717d21a44f208abc73422dcb23e3f3073a86eef62f732a52ebd1e",
    "3718d36d2cb75fb66ac24ef4f17eb4f03490f81da1db70acb15cb69b161e7bb3",
    "d70b98e68dcea16efa61c282165b0e01c6d500db26956adb2a32095ee5cecfe6",
    "fdd96fe30dd08f1fd730331b785890253874b76f014c0bb54d1e6c8afa5e5828",
    "0f3aaa2217e56fc2bae385fd5ecde04ee524e782f8c8fa111767fb8bcf958713",
    "0145e0f62ec75d645df9a9a24b81d5462811abd8c86b994b361abb4124fb18d9",
    "1c643c8672e4a27d8d0c725c17da8448f9dadc49ebb932ebd5820f9fd4f4b329",
    "c675fae5927e273174fac21e6485397a9f75f3745e932015a55401377dff0aef",
    "1c99fde53cb42839fed2e8418398f978854863183738e3b7153b03d0bf342578",
    "36a694aa9d352ea39a90c87a78a7bdbbcc5bac734a5a631a4b8f0d4e1596fd75",
    "cf70915424cc469006dd4696382986c8b6f303f6d8065570529e144daf355934",
    "cb2c49c2210764acfe3be1a73507e60edc1f108d5ea7d883f4254727b96f1d49",
    "70815cb78595dbaf817b22d4c06617644cb21ecc8ee14a8aa35866a2c8d3eb44",
    "a70ba4699f9551dbcd29c29a1db79aeee32d624af5236669b4f8fa7438e53039",
    "13f84b4d634663656ff81200d944d708deeae92aa7ec9769e6f1706f129a6bd1",
    "ac0ffc1e933de83a5f05fb2a39cf9142dafe70a72322574a1622bffe8e82fe0b",
    "19fd3bad77c1036407efc7f1c77cf45a7e9e202fc8f80621d937c0fce9e2b4c2",
    "cbf59a6255f2721c2f3bc23f3bca8e0f90276b0da8f07bc7421e862a3009cf6f",
    "e4664eb00fd10ed502e5d92b508a55ed5a798af8d101a942f5df0da92995c2d1",
    "aa44d7a37f6aa1dd63cb8169f852af145f6b8b3f46856eb8982ec57bb064b712",
    "a59d19faff14084aaad3c5ff734794ec4a9880f1fdbe78b3339125ac480653a1",
];

fn sha256_hex(text: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    super::checkpoint::hex_prefix(&Sha256::digest(text), 32)
}

#[must_use]
pub fn task_sizing_path(home: &Path) -> PathBuf {
    home.join("skills").join("task-sizing").join("SKILL.md")
}

/// Writes the default skill unless the person already has one. The file appears whole or not at
/// all: a tokio file write can still be in flight when `write_all` returns, and Captain's first
/// message read an empty skill right after the file appeared (blackbox, under load, 12/19).
pub async fn ensure_task_sizing_skill(home: &Path) -> PathBuf {
    let path = task_sizing_path(home);
    if let Ok(old) = tokio::fs::read(&path).await {
        if EARLIER_DEFAULTS.contains(&sha256_hex(&old).as_str()) {
            let target = path.clone();
            let swapped =
                tokio::task::spawn_blocking(move || replace(&target, TASK_SIZING_SKILL)).await;
            if let Ok(Err(e)) = swapped {
                tracing::warn!(error = %e, "task-sizing skill not updated");
            }
        }
        return path;
    }
    if tokio::fs::metadata(&path).await.is_ok() {
        return path;
    }
    let target = path.clone();
    let wrote = tokio::task::spawn_blocking(move || write_once(&target, TASK_SIZING_SKILL)).await;
    if let Ok(Err(e)) = wrote {
        tracing::warn!(error = %e, "task-sizing skill not written");
    }
    path
}

/// Writes `text` to `path` unless something is there already: into a temporary file first, then
/// hard-linked into place, which fails rather than replace a skill the person wrote meanwhile.
fn write_once(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    std::fs::create_dir_all(dir)?;
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(".SKILL.md.{}.{n}.tmp", std::process::id()));
    let linked = (|| {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        match std::fs::hard_link(&tmp, path) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => Err(e),
            _ => Ok(()),
        }
    })();
    let _ = std::fs::remove_file(&tmp);
    linked
}

/// Swaps in `text` whole (a rename), so a reader sees the old file or the new one, never a part.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    let tmp = dir.join(format!(".SKILL.md.{}.upgrade.tmp", std::process::id()));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// The skill as Captain's instructions carry it: its whole text, so no first message has to.
/// Unreadable, it is still named, for Captain to read itself.
pub async fn task_sizing_block(path: &Path, default_model: &str) -> String {
    match tokio::fs::read_to_string(path).await {
        Ok(text) => format!(
            "Your task-sizing skill, from {}, follows. Follow it before you create tasks for new work. The person edits that file; when they do, you are handed the new text with their next message.\n\n<<<skill\n{}\n>>>\n\nThe default model here is `{default_model}`.",
            path.display(),
            text.trim()
        ),
        Err(_) => format!(
            "Before you create tasks for new work, read the skill file {} with the Read tool and follow it.",
            path.display()
        ),
    }
}

#[cfg(test)]
mod tests;

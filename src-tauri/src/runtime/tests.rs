use super::*;
use sha2::{Digest, Sha256};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct TestDir(PathBuf);
impl TestDir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "thoth-runtime-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn installs_verified_binary_and_keeps_directories_private() {
    let dir = TestDir::new();
    let bytes = b"fake claude executable";
    let path = install_bytes(&dir.0, bytes, &sha(bytes)).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o500
    );
    let account = account_dir(&dir.0, "account-1").unwrap();
    assert_eq!(
        std::fs::metadata(account).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn bad_hash_or_partial_file_cannot_replace_or_run_binary() {
    let dir = TestDir::new();
    let good = b"good binary";
    let path = install_bytes(&dir.0, good, &sha(good)).unwrap();
    assert!(install_bytes(&dir.0, b"partial", &sha(good)).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), good);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::write(&path, b"partial").unwrap();
    assert!(verified_binary(&dir.0, &sha(good)).is_err());
}

#[test]
fn rejects_symlinks_and_unsafe_account_names() {
    let dir = TestDir::new();
    let outside = TestDir::new();
    symlink(&outside.0, dir.0.join("accounts")).unwrap();
    assert!(account_dir(&dir.0, "account-1").is_err());
    assert!(account_dir(&dir.0, "../escape").is_err());
    assert!(account_dir(&dir.0, "Account-A").is_err());
    symlink(&outside.0, dir.0.join("runtime")).unwrap();
    assert!(install_bytes(&dir.0, b"binary", &sha(b"binary")).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn auth_status_runs_only_verified_binary_with_its_account_environment() {
    let dir = TestDir::new();
    let fake = br##"#!/bin/sh
[ "$1" = auth ] && [ "$2" = status ] && [ "$3" = --json ] || exit 2
printf '{"loggedIn":true,"configDirectory":"%s"}' "$CLAUDE_CONFIG_DIR"
printf called > "$CLAUDE_CONFIG_DIR/called"
"##;
    let path = install_bytes(&dir.0, fake, &sha(fake)).unwrap();
    let result = auth_status_with(&dir.0, "first", &sha(fake)).unwrap();
    assert_eq!(result.logged_in, true);
    assert!(dir.0.join("accounts/first/called").is_file());
    let second = auth_status_with(&dir.0, "second", &sha(fake)).unwrap();
    assert_eq!(second.logged_in, true);
    std::fs::remove_file(dir.0.join("accounts/first/called")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::write(&path, b"#!/bin/sh\ntouch called\n").unwrap();
    assert!(auth_status_with(&dir.0, "first", &sha(fake)).is_err());
    assert!(!dir.0.join("accounts/first/called").exists());
}

#[test]
fn refuses_symlink_at_installed_executable() {
    let dir = TestDir::new();
    let outside = TestDir::new();
    let bytes = b"untrusted";
    let target = outside.0.join("claude");
    std::fs::write(&target, bytes).unwrap();
    let runtime = private_dir(&dir.0, "runtime").unwrap();
    symlink(&target, runtime.join("claude")).unwrap();
    assert!(verified_binary(&dir.0, &sha(bytes)).is_err());
    assert!(auth_status_with(&dir.0, "first", &sha(bytes)).is_err());
}

#[test]
fn manifest_matches_the_pinned_installer_constants() {
    let manifest: serde_json::Value = serde_json::from_str(include_str!("manifest.json")).unwrap();
    assert_eq!(manifest["platform"], "darwin-arm64");
    assert_eq!(manifest["version"], VERSION);
    assert_eq!(manifest["url"], URL);
    assert!(URL.starts_with("https://"));
    assert_eq!(manifest["archive_sha256"], ARCHIVE_SHA);
    assert_eq!(manifest["binary_sha256"], BINARY_SHA);
}

#[cfg(target_os = "macos")]
#[test]
fn archive_is_verified_before_extraction_and_only_a_complete_binary_is_published() {
    let dir = TestDir::new();
    let source = TestDir::new();
    std::fs::create_dir(source.0.join("package")).unwrap();
    let binary = b"#!/bin/sh\nprintf invoked > \"$CLAUDE_CONFIG_DIR/called\"\nprintf '{\"loggedIn\":true,\"configDirectory\":\"%s\"}\\n' \"$CLAUDE_CONFIG_DIR\"\n";
    std::fs::write(source.0.join("package/claude"), binary).unwrap();
    let archive = source.0.join("fake.tgz");
    assert!(
        std::process::Command::new("/usr/bin/tar")
            .args(["-czf"])
            .arg(&archive)
            .arg("-C")
            .arg(&source.0)
            .arg("package/claude")
            .status()
            .unwrap()
            .success()
    );
    let bytes = std::fs::read(&archive).unwrap();
    let runtime = private_dir(&dir.0, "runtime").unwrap();
    assert!(install_archive(&runtime, &archive, &sha(b"wrong"), &sha(binary)).is_err());
    assert!(!runtime.join("claude").exists());
    assert!(install_archive(&runtime, &archive, &sha(&bytes), &sha(b"wrong")).is_err());
    assert!(!runtime.join("claude").exists());
    let path = install_archive(&runtime, &archive, &sha(&bytes), &sha(binary)).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), binary);
    assert_eq!(
        auth_status_with(&dir.0, "first", &sha(binary)).unwrap(),
        AuthStatus { logged_in: true }
    );
}

#[test]
fn refuses_writable_parent_and_hardlinked_binary() {
    let dir = TestDir::new();
    std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(0o777)).unwrap();
    assert!(account_dir(&dir.0, "first").is_err());
    std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(0o700)).unwrap();
    let binary = install_bytes(&dir.0, b"fake", &sha(b"fake")).unwrap();
    std::fs::hard_link(&binary, dir.0.join("other-link")).unwrap();
    assert!(verified_binary(&dir.0, &sha(b"fake")).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn rejects_wrong_status_shape_exit_directory_and_oversized_output() {
    let dir = TestDir::new();
    for script in [
        "printf '{}'",
        "printf '{\"loggedIn\":true,\"configDirectory\":\"/wrong\"}'",
        "printf '{\"loggedIn\":true,\"configDirectory\":\"%s\"}' \"$CLAUDE_CONFIG_DIR\"; exit 3",
        "yes x | head -c 70000",
    ] {
        let fake = format!("#!/bin/sh\n{script}\n");
        install_bytes(&dir.0, fake.as_bytes(), &sha(fake.as_bytes())).unwrap();
        assert!(auth_status_with(&dir.0, "first", &sha(fake.as_bytes())).is_err());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn auth_timeout_kills_the_fake_process() {
    let dir = TestDir::new();
    let fake = b"#!/bin/sh\nwhile :; do :; done\n";
    install_bytes(&dir.0, fake, &sha(fake)).unwrap();
    let error = auth_status_with_timeout(
        &dir.0,
        "first",
        &sha(fake),
        std::time::Duration::from_millis(100),
    )
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
}

#[cfg(target_os = "macos")]
#[test]
fn signed_out_status_accepts_only_exit_one_and_returns_no_extra_fields() {
    let dir = TestDir::new();
    let fake = br##"#!/bin/sh
printf '{"loggedIn":false,"configDirectory":"%s","secret":"discard"}' "$CLAUDE_CONFIG_DIR"
exit 1
"##;
    install_bytes(&dir.0, fake, &sha(fake)).unwrap();
    assert_eq!(
        auth_status_with(&dir.0, "first", &sha(fake)).unwrap(),
        AuthStatus { logged_in: false }
    );
}

#[test]
fn failed_archive_verification_keeps_prior_binary_and_cleans_temps() {
    let dir = TestDir::new();
    let source = TestDir::new();
    std::fs::create_dir(source.0.join("package")).unwrap();
    std::fs::write(source.0.join("package/claude"), b"bad binary").unwrap();
    let archive = source.0.join("fake.tgz");
    assert!(
        std::process::Command::new("/usr/bin/tar")
            .args(["-czf"])
            .arg(&archive)
            .arg("-C")
            .arg(&source.0)
            .arg("package/claude")
            .status()
            .unwrap()
            .success()
    );
    let good = b"old binary";
    let path = install_bytes(&dir.0, good, &sha(good)).unwrap();
    let runtime = dir.0.join("runtime");
    let archive_hash = sha(&std::fs::read(&archive).unwrap());
    assert!(install_archive(&runtime, &archive, &archive_hash, &sha(good)).is_err());
    assert_eq!(std::fs::read(path).unwrap(), good);
    assert_eq!(std::fs::read_dir(runtime).unwrap().count(), 1);
}

#[test]
fn sandbox_profile_escapes_paths_and_rejects_controls() {
    let dir = TestDir::new();
    let strange = dir.0.join("space \"quote\\ไทย");
    std::fs::create_dir(&strange).unwrap();
    let quoted = sandbox::quote(&strange).unwrap();
    assert!(quoted.contains("\\\"quote\\\\ไทย"));
    assert!(sandbox::quote(&dir.0.join("bad\npath")).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn sandbox_denies_home_and_other_accounts_but_allows_own_account() {
    let dir = TestDir::new();
    let home = dir.0.join("home");
    let data = home.join("Library/Thoth");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mine = account_dir(&data, "mine").unwrap();
    let other = account_dir(&data, "other").unwrap();
    let secret = home.join(".ssh");
    std::fs::create_dir(&secret).unwrap();
    let secret_file = secret.join("secret");
    let other_file = other.join("secret");
    let my_file = mine.join("ok");
    std::fs::write(&secret_file, "secret").unwrap();
    std::fs::write(&other_file, "secret").unwrap();
    std::fs::write(&my_file, "ok").unwrap();
    let link = mine.join("escape");
    symlink(&secret_file, &link).unwrap();
    let profile = sandbox::profile(&home, &data, &mine, Path::new("/bin/cat"), &mine).unwrap();
    let read = |path: &Path| {
        std::process::Command::new("/usr/bin/sandbox-exec")
            .args(["-p", &profile, "/bin/cat"])
            .arg(path)
            .output()
            .unwrap()
    };
    assert!(read(&my_file).status.success());
    assert!(!read(&secret_file).status.success());
    assert!(!read(&other_file).status.success());
    assert!(!read(&link).status.success());
}

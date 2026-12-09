//! The pinned CLI performs OAuth. Only an approved browser URL crosses back into Rust.
use std::path::Path;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, PartialEq, Eq)]
pub enum LoginError {
    Failed,
    Keychain,
}

/// Serializes cancel, spawn, and reap so no signal can target a recycled process group.
#[derive(Default)]
pub struct LoginControl {
    cancelled: AtomicBool,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    group: Mutex<Option<libc::pid_t>>,
}

impl LoginControl {
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if let Some(pid) = self.group.lock().unwrap().take() {
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
}

#[cfg(any(test, all(target_os = "macos", target_arch = "aarch64")))]
fn browser_url(text: &str) -> Option<tauri::Url> {
    if text
        .bytes()
        .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return None;
    }
    let (authority, rest) = text.strip_prefix("https://")?.split_once('/')?;
    let (path, _) = rest.split_once('?')?;
    if !matches!(authority, "claude.ai" | "claude.com")
        || !matches!(path, "oauth/authorize" | "cai/oauth/authorize")
    {
        return None;
    }
    let url = tauri::Url::parse(text).ok()?;
    if url.fragment().is_some() {
        return None;
    }
    let mut redirects = url.query_pairs().filter(|(key, _)| key == "redirect_uri");
    let (_, redirect) = redirects.next()?;
    if redirects.next().is_some() {
        return None;
    }
    let (port, path) = redirect
        .strip_prefix("http://localhost:")?
        .split_once('/')?;
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port = port.parse::<u16>().ok()?;
    (port >= 1024 && path == "callback").then_some(url)
}

// Only the process's account directory is writable in the sandbox. The exact helper file
// and its interpreter are executable only in the login profile, never in the chat profile.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const BROWSER_HELPER: &str = r#"#!/bin/dash
umask 077
set -C
[ "$#" -eq 1 ] || exit 2
printf '%s\n' "$1" > "$THOTH_CLAUDE_BROWSER_URL"
"#;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(super) fn browser_helper(data: &Path) -> std::io::Result<super::TempFile> {
    use super::*;
    use std::io::Write;
    let dir = private_dir(data, "helpers")?;
    let (path, mut file) = temporary(&dir)?;
    let helper = TempFile(path);
    file.write_all(BROWSER_HELPER.as_bytes())?;
    file.set_permissions(fs::Permissions::from_mode(0o500))?;
    file.sync_all()?;
    Ok(helper)
}

#[cfg(any(test, target_os = "macos"))]
pub(super) fn private_file(
    path: &Path,
    mode_mask: u32,
    mode: u32,
) -> std::io::Result<Option<std::fs::File>> {
    use std::fs::OpenOptions;
    use std::io::ErrorKind;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let stat = file.metadata()?;
    if !stat.is_file()
        || stat.nlink() != 1
        || stat.uid() != crate::codex::user_id()
        || stat.mode() & mode_mask != mode
    {
        return Err(super::invalid("unsafe login output file"));
    }
    Ok(Some(file))
}

#[cfg(any(test, all(target_os = "macos", target_arch = "aarch64")))]
fn read_browser_url(file: &Path) -> std::io::Result<Option<tauri::Url>> {
    use std::io::Read;
    let Some(file) = private_file(file, 0o7777, 0o600)? else {
        return Ok(None);
    };
    const LIMIT: u64 = 4096;
    if file.metadata()?.len() > LIMIT {
        return Err(super::invalid("oversized login URL"));
    }
    let mut text = String::new();
    file.take(LIMIT + 1).read_to_string(&mut text)?;
    if text.len() > LIMIT as usize {
        return Err(super::invalid("oversized login URL"));
    }
    // The helper uses one printf with a trailing newline. An incomplete write may be visible briefly.
    let Some(text) = text.strip_suffix('\n') else {
        return Ok(None);
    };
    browser_url(text)
        .map(Some)
        .ok_or_else(|| super::invalid("invalid login URL"))
}

#[cfg(any(test, all(target_os = "macos", target_arch = "aarch64")))]
fn keychain_save_failed(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    line.contains("couldn't save your login") || line.contains("couldn’t save your login")
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn login(
    data: &Path,
    account: &str,
    cancel: &LoginControl,
    open: impl FnOnce(&str) -> Result<(), ()>,
) -> Result<(), LoginError> {
    login_with_cache(
        data,
        account,
        super::BINARY_SHA,
        std::time::Duration::from_secs(600),
        cancel,
        Some(&super::VERIFIED),
        true,
        super::verify_signature,
        open,
    )
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn login_with_cache(
    data: &Path,
    account: &str,
    expected: &str,
    timeout: std::time::Duration,
    cancel: &LoginControl,
    cache: Option<&super::BinaryCache>,
    require_signature: bool,
    verifier: impl FnOnce(&Path, std::time::Instant) -> std::io::Result<()>,
    open: impl FnOnce(&str) -> Result<(), ()>,
) -> Result<(), LoginError> {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let mut prepared_canonical = None;
    let outcome = (|| -> Result<(), LoginError> {
        let fail = |_| LoginError::Failed;
        let deadline = Instant::now() + timeout;
        let config = account_dir(data, account).map_err(fail)?;
        let temp = process_temp(&config).map_err(fail)?;
        let home = crate::workspace::folder::account_home(crate::codex::user_id())
            .ok_or(LoginError::Failed)?;
        let prepared = prepare_binary_with(
            data,
            expected,
            (Instant::now() + Duration::from_secs(10)).min(deadline),
            cache,
            require_signature,
            || {},
            verifier,
        )
        .map_err(fail)?;
        let binary = prepared.canonical().to_path_buf();
        prepared_canonical = Some(binary.clone());
        let extra_home = std::env::var_os("HOME").map(PathBuf::from);
        let helper = browser_helper(data).map_err(fail)?;
        let helper_path = helper.0.canonicalize().map_err(fail)?;
        let url_file = temp.0.join("browser-url");
        let mut profile = sandbox::profile(
            &home,
            data,
            &config,
            &binary,
            &temp.0,
            extra_home.as_deref(),
        )
        .map_err(fail)?;
        let credential_helper = CredentialHelper::new(data).map_err(fail)?;
        credential_helper.allow_in(&mut profile).map_err(fail)?;
        sandbox::allow_shell_helper(&mut profile, &helper_path).map_err(fail)?;
        if prepared.check_unchanged_with(cache).is_err() || cancel.cancelled() {
            return Err(LoginError::Failed);
        }

        let (reader, writer) = std::io::pipe().map_err(fail)?;
        let stderr = writer.try_clone().map_err(fail)?;
        let mut command = Command::new("/usr/bin/sandbox-exec");
        command
            .args(["-p", &profile])
            .arg(&binary)
            .args(["auth", "login", "--claudeai"])
            .env_clear()
            .env("CLAUDE_CONFIG_DIR", &config)
            .env("DISABLE_AUTOUPDATER", "1")
            .env("BROWSER", &helper_path)
            .env("THOTH_CLAUDE_BROWSER_URL", &url_file)
            .current_dir(&config)
            .stdin(Stdio::null())
            .stdout(writer)
            .stderr(stderr)
            .process_group(0);
        for key in CORE_ENV {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command
            .env("TMPDIR", &temp.0)
            .env("HOME", &home)
            .env("PATH", &credential_helper.dir.0);
        let mut child = {
            let mut group = cancel.group.lock().unwrap();
            if cancel.cancelled() {
                return Err(LoginError::Failed);
            }
            let child = command.spawn().map_err(fail)?;
            drop(prepared);
            *group = Some(child.id() as libc::pid_t);
            child
        };
        drop(command); // close the parent's write ends
        let browser_deadline = Instant::now() + Duration::from_secs(30);
        enum Event {
            Keychain,
            Broken,
        }
        let (tx, rx) = mpsc::sync_channel(8);
        let read = std::thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            let mut bytes = Vec::new();
            loop {
                bytes.clear();
                match reader.by_ref().take(16_385).read_until(b'\n', &mut bytes) {
                    Ok(0) => break,
                    Ok(n) if n <= 16_384 => {}
                    _ => {
                        let _ = tx.send(Event::Broken);
                        break;
                    }
                }
                let Ok(line) = std::str::from_utf8(&bytes) else {
                    continue;
                };
                if keychain_save_failed(line) {
                    let _ = tx.send(Event::Keychain);
                    break;
                }
            }
        });
        let mut open = Some(open);
        let mut reaped = false;
        let result = loop {
            if cancel.cancelled() || Instant::now() >= deadline {
                break Err(LoginError::Failed);
            }
            if open.is_some() {
                if Instant::now() >= browser_deadline {
                    break Err(LoginError::Failed);
                }
                match read_browser_url(&url_file) {
                    Ok(Some(url)) if !cancel.cancelled() => {
                        // Keep the OAuth URL on disk only until it has been read and validated.
                        if fs::remove_file(&url_file).is_err()
                            || open.take().unwrap()(url.as_str()).is_err()
                        {
                            break Err(LoginError::Failed);
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break Err(LoginError::Failed),
                }
            }
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Event::Keychain) => break Err(LoginError::Keychain),
                Ok(Event::Broken) => break Err(LoginError::Failed),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let exited = {
                        let mut group = cancel.group.lock().unwrap();
                        let status = child.try_wait();
                        if matches!(status, Ok(Some(_))) {
                            *group = None;
                        }
                        status
                    };
                    match exited {
                        Ok(Some(status)) => {
                            reaped = true;
                            break if status.success() {
                                Ok(())
                            } else {
                                Err(LoginError::Failed)
                            };
                        }
                        Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                        Err(_) => break Err(LoginError::Failed),
                    }
                }
            }
        };
        drop(rx);
        if !reaped {
            if let Some(pid) = cancel.group.lock().unwrap().take() {
                unsafe {
                    libc::kill(-pid, libc::SIGKILL);
                }
            }
            let _ = child.wait();
        }
        let _ = read.join();
        result?;
        // Check permissions on the opened descriptor; CredentialHelper forces file fallback, so missing credentials fail closed.
        private_file(&config.join(".credentials.json"), 0o077, 0)
            .map_err(fail)?
            .ok_or(LoginError::Failed)?;
        Ok(())
    })();
    if outcome.is_err()
        && let Some(cache) = cache
    {
        cache.invalidate_in(prepared_canonical.as_deref(), data, expected);
    }
    outcome
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub fn login(
    _: &Path,
    _: &str,
    _: &LoginControl,
    _: impl FnOnce(&str) -> Result<(), ()>,
) -> Result<(), LoginError> {
    Err(LoginError::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_keychain_save_failure_with_either_apostrophe() {
        assert!(keychain_save_failed("Couldn't save your login"));
        assert!(keychain_save_failed("Couldn’t save your login"));
        assert!(!keychain_save_failed("Sign-in didn’t finish"));
    }

    #[test]
    fn opens_only_official_oauth_urls_with_one_loopback_callback() {
        for endpoint in [
            "https://claude.ai/oauth/authorize",
            "https://claude.com/cai/oauth/authorize",
        ] {
            let url = format!(
                "{endpoint}?redirect_uri=http%3A%2F%2Flocalhost%3A49152%2Fcallback&state=example"
            );
            assert!(browser_url(&url).is_some());
        }
        for endpoint in [
            "http://claude.ai/oauth/authorize",
            "https://claude.ai.evil.test/oauth/authorize",
            "https://a@claude.ai/oauth/authorize",
            "https://@claude.ai/oauth/authorize",
            "https://claude.ai:443/oauth/authorize",
            "https://claude.ai/redirect",
        ] {
            assert!(
                browser_url(&format!(
                    "{endpoint}?redirect_uri=http://localhost:1024/callback"
                ))
                .is_none()
            );
        }
        for redirect in [
            "https://localhost:49152/callback",
            "http://127.0.0.1:49152/callback",
            "http://user@localhost:49152/callback",
            "http://localhost/callback",
            "http://localhost:1023/callback",
            "http://localhost:65536/callback",
            "http://localhost:49152/callback?extra=x",
            "http://localhost:49152/x/../callback",
            "http://localhost:49152/callback%23fragment",
            "http://localhost:49152/callback#fragment",
            "http://localhost:49152/callback&redirect_uri=http://localhost:49153/callback",
        ] {
            assert!(
                browser_url(&format!(
                    "https://claude.ai/oauth/authorize?redirect_uri={redirect}"
                ))
                .is_none()
            );
        }
        assert!(browser_url("https://claude.ai/oauth/authorize?state=example").is_none());
    }

    #[test]
    fn login_files_reject_public_permissions_links_and_oversized_urls() {
        use crate::runtime::{TempFile, temporary};
        use std::io::Write;
        use std::os::unix::fs::{PermissionsExt, symlink};
        let (path, mut file) = temporary(&std::env::temp_dir()).unwrap();
        let source = TempFile(path);
        let url =
            b"https://claude.ai/oauth/authorize?redirect_uri=http://localhost:1024/callback\n";
        file.write_all(url).unwrap();
        assert!(read_browser_url(&source.0).unwrap().is_some());
        file.set_permissions(std::fs::Permissions::from_mode(0o644))
            .unwrap();
        assert!(private_file(&source.0, 0o077, 0).is_err());
        assert!(read_browser_url(&source.0).is_err());
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .unwrap();
        let symbolic = TempFile(source.0.with_extension("symbolic"));
        symlink(&source.0, &symbolic.0).unwrap();
        assert!(private_file(&symbolic.0, 0o077, 0).is_err());
        let hard = TempFile(source.0.with_extension("hard"));
        std::fs::hard_link(&source.0, &hard.0).unwrap();
        assert!(private_file(&source.0, 0o077, 0).is_err());
        drop(hard);
        file.set_len(4097).unwrap();
        assert!(read_browser_url(&source.0).is_err());
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    #[ignore = "downloads the pinned Claude CLI and initiates OAuth in a temporary account"]
    fn pinned_cli_relays_oauth_url_under_the_login_sandbox() {
        use crate::runtime::{auth_status, install, process_temp};
        use std::cell::Cell;

        let dir = process_temp(&std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let account = "test";
        install(&dir.0).expect("install pinned Claude CLI");
        assert!(!auth_status(&dir.0, account).unwrap().logged_in);

        let control = LoginControl::default();
        let captured = Cell::new(false);
        let result = login(&dir.0, account, &control, |_| {
            captured.set(true);
            control.cancel();
            Ok(())
        });
        assert!(
            captured.get(),
            "validated browser URL never reached Rust: {result:?}"
        );
        assert_eq!(result, Err(LoginError::Failed));
        assert!(!auth_status(&dir.0, account).unwrap().logged_in);
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn browser_helper_runs_only_under_the_login_profile() {
        use crate::runtime::{ProcessTemp, account_dir, process_temp, sandbox, temporary};
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        use std::process::{Command, Stdio};

        let (seed, _) = temporary(&std::env::temp_dir()).unwrap();
        let _seed = crate::runtime::TempFile(seed.clone());
        let private = ProcessTemp(seed.with_extension("login"));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&private.0)
            .unwrap();
        let account = account_dir(&private.0, "fake").unwrap();
        let temp = process_temp(&account).unwrap();
        let url_file = temp.0.join("browser-url");
        let helper = browser_helper(&private.0).unwrap();
        let helper_path = helper.0.canonicalize().unwrap();
        assert!(!helper_path.starts_with(account.canonicalize().unwrap()));
        assert_eq!(
            std::fs::metadata(&helper_path).unwrap().mode() & 0o7777,
            0o500
        );
        let home = crate::workspace::folder::account_home(crate::codex::user_id()).unwrap();
        let mut profile = sandbox::profile(
            &home,
            &private.0,
            &account,
            Path::new("/usr/bin/true"),
            &temp.0,
            None,
        )
        .unwrap();
        let invoke = |profile: &str| {
            Command::new("/usr/bin/sandbox-exec")
                .args(["-p", profile])
                .arg(&helper_path)
                .arg(
                    "https://claude.ai/oauth/authorize?redirect_uri=http://localhost:1024/callback",
                )
                .env_clear()
                .env("THOTH_CLAUDE_BROWSER_URL", &url_file)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(Stdio::null())
                .status()
                .unwrap()
                .success()
        };
        assert!(!invoke(&profile));
        assert!(!url_file.exists());
        sandbox::allow_shell_helper(&mut profile, &helper_path).unwrap();
        assert!(invoke(&profile));
        assert!(read_browser_url(&url_file).unwrap().is_some());
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn login_clears_cache_on_error_and_fails_closed() {
        use crate::runtime::{
            BinaryCache, ProcessTemp, install_bytes, prepare_binary_with, temporary,
        };
        use sha2::{Digest, Sha256};
        use std::process::Command;
        use std::time::{Duration, Instant};

        let (seed, _) = temporary(&std::env::temp_dir()).unwrap();
        let _seed = crate::runtime::TempFile(seed.clone());
        let dir = ProcessTemp(seed.with_extension("login-cache"));
        std::fs::create_dir(&dir.0).unwrap();

        let source = dir.0.join("fake-login.c");
        let output = dir.0.join("fake-login-bin");
        std::fs::write(
            &source,
            r#"
            #include <stdio.h>
            #include <stdlib.h>
            int main(void) {
                const char *cfg = getenv("CLAUDE_CONFIG_DIR");
                char flag[4096];
                snprintf(flag, sizeof(flag), "%s/mode", cfg);
                FILE *f = fopen(flag, "r");
                int mode = 0;
                if (f) { fscanf(f, "%d", &mode); fclose(f); }
                if (mode == 1) { puts("Couldn't save your login"); return 1; }
                if (mode == 2) { return 0; }
                return 1;
            }
            "#,
        )
        .unwrap();
        assert!(
            Command::new("/usr/bin/cc")
                .args(["-o"])
                .arg(&output)
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let bytes = std::fs::read(&output).unwrap();
        let expected: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let path = install_bytes(&dir.0, &bytes, &expected).unwrap();
        let canonical = std::fs::canonicalize(&path).unwrap();
        let cache = BinaryCache::default();

        let warm = || {
            prepare_binary_with(
                &dir.0,
                &expected,
                Instant::now() + Duration::from_secs(10),
                Some(&cache),
                false,
                || {},
                |_, _| Ok(()),
            )
            .unwrap();
            assert!(cache.contains(&canonical, &expected));
        };

        // Pre-prepare error: invalid account id.
        warm();
        let control = LoginControl::default();
        assert_eq!(
            login_with_cache(
                &dir.0,
                "../bad",
                &expected,
                Duration::from_secs(10),
                &control,
                Some(&cache),
                false,
                |_, _| Ok(()),
                |_| Ok(()),
            ),
            Err(LoginError::Failed)
        );
        assert!(!cache.contains(&canonical, &expected));

        // Pre-cancelled LoginControl after prepare_binary_with.
        warm();
        let cancelled = LoginControl::default();
        cancelled.cancel();
        assert_eq!(
            login_with_cache(
                &dir.0,
                "first",
                &expected,
                Duration::from_secs(10),
                &cancelled,
                Some(&cache),
                false,
                |_, _| Ok(()),
                |_| Ok(()),
            ),
            Err(LoginError::Failed)
        );
        assert!(!cache.contains(&canonical, &expected));

        // Keychain error, missing credentials file, and non-zero exit all clear cache.
        let mode_file = dir.0.join("accounts/first/mode");
        for (mode, expected_err) in [
            ("1", LoginError::Keychain),
            ("2", LoginError::Failed),
            ("3", LoginError::Failed),
        ] {
            warm();
            std::fs::write(&mode_file, mode).unwrap();
            let control = LoginControl::default();
            assert_eq!(
                login_with_cache(
                    &dir.0,
                    "first",
                    &expected,
                    Duration::from_secs(10),
                    &control,
                    Some(&cache),
                    false,
                    |_, _| Ok(()),
                    |_| Ok(()),
                ),
                Err(expected_err),
                "mode {mode} must fail"
            );
            assert!(
                !cache.contains(&canonical, &expected),
                "mode {mode} must evict cache"
            );
        }
    }
}

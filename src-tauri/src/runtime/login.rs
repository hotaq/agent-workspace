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
            unsafe { libc::kill(-pid, libc::SIGKILL); }
        }
    }
}

#[cfg(any(test, all(target_os = "macos", target_arch = "aarch64")))]
fn browser_url(text: &str) -> Option<tauri::Url> {
    text.split_whitespace().find_map(|word| {
        let authority = word.strip_prefix("https://")?.split('/').next()?;
        if !matches!(authority, "claude.ai" | "claude.com") {
            return None;
        }
        let url = tauri::Url::parse(word).ok()?;
        (url.path() == "/oauth/authorize" && url.query().is_some() && url.fragment().is_none())
            .then_some(url)
    })
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn login(
    data: &Path,
    account: &str,
    cancel: &LoginControl,
    open: impl FnOnce(&str) -> Result<(), ()>,
) -> Result<(), LoginError> {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let fail = |_| LoginError::Failed;
    let deadline = Instant::now() + Duration::from_secs(600);
    let config = account_dir(data, account).map_err(fail)?;
    let temp = process_temp(&config).map_err(fail)?;
    let home = crate::workspace::folder::account_home(crate::codex::user_id()).ok_or(LoginError::Failed)?;
    let path = verified_binary(data, BINARY_SHA).map_err(fail)?;
    let binary = path.canonicalize().map_err(fail)?;
    let verified = open_verified(&path, BINARY_SHA).map_err(fail)?.metadata().map_err(fail)?;
    verify_signature(&binary, (Instant::now() + Duration::from_secs(10)).min(deadline)).map_err(fail)?;
    let extra_home = std::env::var_os("HOME").map(PathBuf::from);
    let profile = sandbox::profile(&home, data, &config, &binary, &temp.0, extra_home.as_deref()).map_err(fail)?;
    let current = fs::symlink_metadata(&binary).map_err(fail)?;
    if !current.is_file() || current.ino() != verified.ino() || current.dev() != verified.dev()
        || current.mode() & 0o777 != 0o500 || cancel.cancelled()
    {
        return Err(LoginError::Failed);
    }

    let (reader, writer) = std::io::pipe().map_err(fail)?;
    let stderr = writer.try_clone().map_err(fail)?;
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command.args(["-p", &profile]).arg(&binary).args(["auth", "login", "--claudeai"])
        .env_clear()
        .env("CLAUDE_CONFIG_DIR", &config)
        .env("DISABLE_AUTOUPDATER", "1")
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
    command.env("TMPDIR", &temp.0).env("HOME", &home);
    let mut child = {
        let mut group = cancel.group.lock().unwrap();
        if cancel.cancelled() { return Err(LoginError::Failed); }
        let child = command.spawn().map_err(fail)?;
        *group = Some(child.id() as libc::pid_t);
        child
    };
    drop(command); // close the parent's write ends
    enum Event {
        Browser(tauri::Url),
        Keychain,
        Broken,
    }
    let (tx, rx) = mpsc::sync_channel(8);
    let read = std::thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut bytes = Vec::new();
        let mut seen_url = false;
        loop {
            bytes.clear();
            match reader.by_ref().take(16_385).read_until(b'\n', &mut bytes) {
                Ok(0) => break,
                Ok(n) if n <= 16_384 => {}
                _ => { let _ = tx.send(Event::Broken); break; }
            }
            let Ok(line) = std::str::from_utf8(&bytes) else { continue };
            let event = if line.to_ascii_lowercase().contains("couldn't save your login") {
                Some(Event::Keychain)
            } else if !seen_url {
                browser_url(line).map(|url| { seen_url = true; Event::Browser(url) })
            } else { None };
            if let Some(event) = event && tx.send(event).is_err() { break; }
        }
    });
    let mut open = Some(open);
    let mut reaped = false;
    let result = loop {
        if cancel.cancelled() || Instant::now() >= deadline {
            break Err(LoginError::Failed);
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Event::Keychain) => break Err(LoginError::Keychain),
            Ok(Event::Broken) => break Err(LoginError::Failed),
            Ok(Event::Browser(url)) => {
                if let Some(open) = open.take() && open(url.as_str()).is_err() {
                    break Err(LoginError::Failed);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let exited = {
                    let mut group = cancel.group.lock().unwrap();
                    let status = child.try_wait();
                    if matches!(status, Ok(Some(_))) { *group = None; }
                    status
                };
                match exited {
                    Ok(Some(status)) => {
                        reaped = true;
                        break if status.success() { Ok(()) } else { Err(LoginError::Failed) };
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
            unsafe { libc::kill(-pid, libc::SIGKILL); }
        }
        let _ = child.wait();
    }
    let _ = read.join();
    result
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub fn login(_: &Path, _: &str, _: &LoginControl, _: impl FnOnce(&str) -> Result<(), ()>) -> Result<(), LoginError> {
    Err(LoginError::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opens_only_official_oauth_authorize_urls() {
        assert!(browser_url("Open: https://claude.ai/oauth/authorize?state=example").is_some());
        for text in [
            "http://claude.ai/oauth/authorize?state=x",
            "https://claude.ai.evil.test/oauth/authorize?state=x",
            "https://a@claude.ai/oauth/authorize?state=x",
            "https://@claude.ai/oauth/authorize?state=x",
            "https://claude.ai:443/oauth/authorize?state=x",
            "https://claude.ai/redirect?url=example",
        ] { assert!(browser_url(text).is_none()); }
    }
}

//! Private, pinned Claude runtime. No search of PATH or installed Claude.
#[cfg(any(target_os = "macos", test))]
use sha2::{Digest, Sha256};
#[cfg(any(target_os = "macos", test))]
use std::collections::HashMap;
#[cfg(any(target_os = "macos", test))]
use std::fs::{File, OpenOptions};
use std::fs;
use std::io;
#[cfg(any(target_os = "macos", test))]
use std::io::Read;
#[cfg(test)]
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
#[cfg(any(target_os = "macos", test))]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "macos", test))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(any(target_os = "macos", test))]
use std::sync::{LazyLock, Mutex};

#[cfg(any(target_os = "macos", test))]
mod sandbox;
#[cfg(any(target_os = "macos", test))]
pub(crate) mod command;
#[cfg(any(target_os = "macos", test))]
pub(crate) use sandbox::server_profile;
mod folder_paths;
pub(crate) use folder_paths::{Judge, Verdict, case_sensitive as folder_case_sensitive};
#[cfg(test)]
pub(crate) use folder_paths::deny_list as deny_list_for_tests;
mod login;
pub use login::{LoginControl, LoginError, login};
#[cfg(test)]
mod tests;

pub const VERSION: &str = "0.3.358";
pub const URL: &str = "https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk-darwin-arm64/-/claude-agent-sdk-darwin-arm64-0.3.358.tgz";
pub const ARCHIVE_SHA: &str = "06375a25979831f5f7e7c55174856a2370bbc6d8a830302b94e0e3cc64f3c511";
pub const BINARY_SHA: &str = "82c0947e258f28cc8531d6d37fb367f06f2731c9bc06368a54038250c34b8d89";
#[cfg(any(target_os = "macos", test))]
static TEMP: AtomicU64 = AtomicU64::new(0);
#[cfg(any(target_os = "macos", test))]
static VERIFIED: LazyLock<BinaryCache> = LazyLock::new(BinaryCache::default);

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct BinaryIdentity {
    dev: u64,
    ino: u64,
    size: u64,
    mtime: i64,
    mtime_nsec: i64,
    ctime: i64,
    ctime_nsec: i64,
    uid: u32,
    gid: u32,
    mode: u32,
}

#[cfg(any(target_os = "macos", test))]
impl BinaryIdentity {
    fn from_meta(meta: &fs::Metadata) -> io::Result<Self> {
        if !meta.is_file()
            || meta.uid() != unsafe { libc::geteuid() }
            || meta.nlink() != 1
            || meta.mode() & 0o7777 != 0o500
        {
            return Err(invalid("unsafe executable metadata"));
        }
        Ok(Self {
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.size(),
            mtime: meta.mtime(),
            mtime_nsec: meta.mtime_nsec(),
            ctime: meta.ctime(),
            ctime_nsec: meta.ctime_nsec(),
            uid: meta.uid(),
            gid: meta.gid(),
            mode: meta.mode() & 0o7777,
        })
    }
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug)]
struct CachedBinary {
    identity: BinaryIdentity,
    signature_checked: bool,
}

#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
pub(super) struct BinaryCache {
    entries: Mutex<HashMap<(PathBuf, String), CachedBinary>>,
}

#[cfg(any(target_os = "macos", test))]
impl BinaryCache {
    const MAX_ENTRIES: usize = 16;

    fn matches(
        &self,
        canonical: &Path,
        expected: &str,
        identity: &BinaryIdentity,
        require_signature: bool,
    ) -> bool {
        let entries = self.entries.lock().unwrap();
        entries
            .get(&(canonical.to_path_buf(), expected.to_owned()))
            .is_some_and(|cached| {
                cached.identity == *identity && (!require_signature || cached.signature_checked)
            })
    }

    #[cfg(test)]
    fn contains(&self, canonical: &Path, expected: &str) -> bool {
        self.entries
            .lock()
            .unwrap()
            .contains_key(&(canonical.to_path_buf(), expected.to_owned()))
    }

    fn record(
        &self,
        canonical: PathBuf,
        expected: &str,
        identity: BinaryIdentity,
        signature_checked: bool,
    ) {
        let mut entries = self.entries.lock().unwrap();
        let key = (canonical, expected.to_owned());
        if entries.len() >= Self::MAX_ENTRIES && !entries.contains_key(&key) {
            entries.clear();
        }
        let signature_checked = entries
            .get(&key)
            .filter(|existing| existing.identity == identity)
            .is_some_and(|existing| existing.signature_checked)
            || signature_checked;
        entries.insert(
            key,
            CachedBinary {
                identity,
                signature_checked,
            },
        );
    }

    fn invalidate(&self, canonical: &Path, expected: &str) {
        self.entries
            .lock()
            .unwrap()
            .remove(&(canonical.to_path_buf(), expected.to_owned()));
    }

    fn invalidate_in(&self, canonical: Option<&Path>, scope: &Path, expected: &str) {
        let mut entries = self.entries.lock().unwrap();
        if let Some(canonical) = canonical {
            entries.remove(&(canonical.to_path_buf(), expected.to_owned()));
        }
        match fs::canonicalize(scope) {
            Ok(root) => entries.retain(|(path, exp), _| {
                !(exp == expected && (path.starts_with(&root) || path.starts_with(scope)))
            }),
            Err(_) => entries.retain(|(_, exp), _| exp != expected),
        }
    }
}

#[cfg(any(target_os = "macos", test))]
pub(super) struct PreparedBinary {
    canonical: PathBuf,
    expected: String,
    file: File,
    identity: BinaryIdentity,
}

#[cfg(any(target_os = "macos", test))]
impl PreparedBinary {
    pub(super) fn canonical(&self) -> &Path {
        &self.canonical
    }

    pub(super) fn check_unchanged_with(&self, cache: Option<&BinaryCache>) -> io::Result<()> {
        let same = (|| -> io::Result<bool> {
            let fd_identity = BinaryIdentity::from_meta(&self.file.metadata()?)?;
            let path_identity = BinaryIdentity::from_meta(&fs::symlink_metadata(&self.canonical)?)?;
            Ok(fd_identity == self.identity && path_identity == self.identity)
        })();
        match same {
            Ok(true) => Ok(()),
            Ok(false) => {
                if let Some(cache) = cache {
                    cache.invalidate(&self.canonical, &self.expected);
                }
                Err(invalid("runtime changed before spawn"))
            }
            Err(err) => {
                if let Some(cache) = cache {
                    cache.invalidate(&self.canonical, &self.expected);
                }
                Err(err)
            }
        }
    }
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn prepare_binary_with(
    data: &Path,
    expected: &str,
    deadline: std::time::Instant,
    cache: Option<&BinaryCache>,
    require_signature: bool,
    mut on_hash: impl FnMut(),
    verifier: impl FnOnce(&Path, std::time::Instant) -> io::Result<()>,
) -> io::Result<PreparedBinary> {
    let mut prepared_canonical = None;
    let result = (|| -> io::Result<PreparedBinary> {
        if std::time::Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "auth status timeout",
            ));
        }
        let binary = runtime_dir(data, expected)?.join("claude");
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&binary)?;
        let identity = BinaryIdentity::from_meta(&file.metadata()?)?;
        let canonical = fs::canonicalize(&binary)?;
        prepared_canonical = Some(canonical.clone());
        if BinaryIdentity::from_meta(&fs::symlink_metadata(&canonical)?)? != identity {
            return Err(invalid("runtime changed before verification"));
        }
        let prepared = PreparedBinary {
            canonical,
            expected: expected.to_owned(),
            file,
            identity,
        };
        if cache.is_some_and(|c| {
            c.matches(
                &prepared.canonical,
                expected,
                &prepared.identity,
                require_signature,
            )
        }) {
            return Ok(prepared);
        }
        on_hash();
        if digest(&prepared.file)? != expected {
            return Err(invalid("SHA-256 mismatch"));
        }
        if prepared.check_unchanged_with(cache).is_err() {
            return Err(invalid("runtime changed before verification"));
        }
        if require_signature {
            verifier(&prepared.canonical, deadline)?;
        }
        if prepared.check_unchanged_with(cache).is_err() {
            return Err(invalid("runtime changed during verification"));
        }
        if let Some(cache) = cache {
            cache.record(
                prepared.canonical.clone(),
                expected,
                prepared.identity.clone(),
                require_signature,
            );
        }
        Ok(prepared)
    })();
    if result.is_err()
        && let Some(cache) = cache
    {
        cache.invalidate_in(prepared_canonical.as_deref(), data, expected);
    }
    result
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub(crate) fn private_dir(parent: &Path, name: &str) -> io::Result<PathBuf> {
    let parent_meta = fs::symlink_metadata(parent)?;
    if !parent_meta.is_dir()
        || parent_meta.uid() != unsafe { libc::geteuid() }
        || parent_meta.mode() & 0o022 != 0
    {
        return Err(invalid("unsafe parent directory"));
    }
    let path = parent.join(name);
    match fs::DirBuilder::new().mode(0o700).create(&path) {
        Ok(()) => fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e),
    }
    let meta = fs::symlink_metadata(&path)?;
    if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o777 != 0o700 {
        return Err(invalid("unsafe private directory"));
    }
    Ok(path)
}

pub(crate) fn account_dir(data: &Path, id: &str) -> io::Result<PathBuf> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(invalid("invalid account id"));
    }
    private_dir(&private_dir(data, "accounts")?, id)
}

pub(crate) fn chat_cwd(data: &Path, account: &str) -> io::Result<PathBuf> {
    let config = account_dir(data, account)?;
    let cwd = private_dir(&config, "cwd")?;
    if fs::read_dir(&cwd)?.next().is_some() {
        return Err(invalid("Claude working directory is not empty"));
    }
    fs::canonicalize(&cwd)
}

#[cfg(any(target_os = "macos", test))]
fn digest(mut file: &File) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(any(target_os = "macos", test))]
fn open_verified(path: &Path, expected: &str) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.uid() != unsafe { libc::geteuid() }
        || meta.nlink() != 1
        || digest(&file)? != expected
    {
        return Err(invalid("SHA-256 mismatch"));
    }
    Ok(file)
}

#[cfg(any(target_os = "macos", test))]
fn runtime_dir(data: &Path, expected: &str) -> io::Result<PathBuf> {
    if expected.len() != 64
        || !expected
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(invalid("invalid runtime hash"));
    }
    private_dir(&private_dir(data, "runtime")?, expected)
}

#[cfg(any(target_os = "macos", test))]
fn verified_binary(data: &Path, expected: &str) -> io::Result<PathBuf> {
    let dir = runtime_dir(data, expected)?;
    let path = dir.join("claude");
    let file = open_verified(&path, expected)?;
    if file.metadata()?.mode() & 0o777 != 0o500 {
        return Err(invalid("unsafe executable mode"));
    }
    Ok(path)
}

#[cfg(any(target_os = "macos", test))]
fn temporary(dir: &Path) -> io::Result<(PathBuf, File)> {
    for _ in 0..100 {
        let path = dir.join(format!(
            ".tmp-{}-{}",
            std::process::id(),
            TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        match OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
        {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(invalid("cannot create private temporary file"))
}

#[cfg(any(target_os = "macos", test))]
struct TempFile(PathBuf);
#[cfg(any(target_os = "macos", test))]
impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Delete `.tmp-<pid>-<n>` files left by dead processes of ours. Never follows links.
#[cfg(any(target_os = "macos", test))]
fn remove_stale_temps(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|n| n.strip_prefix(".tmp-"))
            .and_then(|n| n.split_once('-'))
            .and_then(|(pid, _)| pid.parse::<i32>().ok())
            .filter(|pid| *pid > 0)
        else {
            continue;
        };
        let alive = unsafe { libc::kill(pid, 0) } == 0
            || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
        let ours = fs::symlink_metadata(entry.path())
            .is_ok_and(|m| m.is_file() && m.uid() == unsafe { libc::geteuid() });
        if !alive && ours {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Open the fixed-name partial archive for appending: a private regular file of ours, never a followed link.
#[cfg(any(target_os = "macos", test))]
fn open_partial(path: &Path) -> io::Result<File> {
    for _ in 0..2 {
        let opened = OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path);
        if let Ok(file) = &opened {
            let meta = file.metadata()?;
            if meta.is_file()
                && meta.uid() == unsafe { libc::geteuid() }
                && meta.nlink() == 1
                && meta.mode() & 0o777 == 0o600
            {
                return opened;
            }
        }
        // A link, foreign or loose file is removed itself, never written through.
        fs::remove_file(path)?;
    }
    Err(invalid("cannot create private partial file"))
}

/// Get the whole archive into `.partial-<sha>`, continuing a partial one. `get(offset, file)` appends
/// the bytes after `offset`; `Unsupported` means the server cannot resume. A wrong SHA-256 deletes the
/// partial and starts over once from zero, so it cannot loop. A failed transfer keeps the partial.
#[cfg(any(target_os = "macos", test))]
fn fetch_archive(
    dir: &Path,
    sha: &str,
    mut get: impl FnMut(u64, File) -> io::Result<()>,
) -> io::Result<PathBuf> {
    let path = dir.join(format!(".partial-{sha}"));
    for _ in 0..2 {
        let file = open_partial(&path)?;
        let offset = file.metadata()?.len();
        if offset == 0 || open_verified(&path, sha).is_err() {
            match get(offset, file) {
                Err(e) if e.kind() == io::ErrorKind::Unsupported && offset > 0 => {
                    fs::remove_file(&path)?;
                    continue;
                }
                other => other?,
            }
        }
        if open_verified(&path, sha).is_ok() {
            return Ok(path);
        }
        fs::remove_file(&path)?;
        if offset == 0 {
            break;
        }
    }
    Err(invalid("runtime download failed"))
}

#[cfg(test)]
fn publish(mut input: impl Read, dir: &Path, expected: &str) -> io::Result<PathBuf> {
    let (name, mut file) = temporary(dir)?;
    let temp = TempFile(name);
    io::copy(&mut input, &mut file)?;
    file.flush()?;
    drop(file);
    publish_file(&temp, dir, expected)
}

#[cfg(any(target_os = "macos", test))]
fn publish_file(temp: &TempFile, dir: &Path, expected: &str) -> io::Result<PathBuf> {
    publish_file_with(temp, dir, expected, Some(&VERIFIED))
}

#[cfg(any(target_os = "macos", test))]
fn publish_file_with(
    temp: &TempFile,
    dir: &Path,
    expected: &str,
    cache: Option<&BinaryCache>,
) -> io::Result<PathBuf> {
    let destination = dir.join("claude");
    let previous = fs::canonicalize(&destination).ok();
    let result = (|| {
        let verified = open_verified(&temp.0, expected)?;
        verified.set_permissions(fs::Permissions::from_mode(0o500))?;
        verified.sync_all()?;
        fs::rename(&temp.0, &destination)?;
        File::open(dir)?.sync_all()?;
        Ok(destination)
    })();
    if let Some(cache) = cache {
        cache.invalidate_in(previous.as_deref(), dir, expected);
        if let Ok(current) = fs::canonicalize(&dir.join("claude")) {
            cache.invalidate(&current, expected);
        }
    }
    result
}

#[cfg(test)]
pub(crate) fn install_bytes(data: &Path, bytes: &[u8], expected: &str) -> io::Result<PathBuf> {
    publish(bytes, &runtime_dir(data, expected)?, expected)
}

/// Download only the pinned macOS arm64 package; verify the archive before extraction and the binary before chmod.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn install(data: &Path) -> io::Result<PathBuf> {
    use std::process::{Command, Stdio};
    let dir = match runtime_dir(data, BINARY_SHA) {
        Ok(dir) => dir,
        Err(e) => {
            VERIFIED.invalidate_in(None, data, BINARY_SHA);
            return Err(e);
        }
    };
    remove_stale_temps(&dir);
    if let Ok(path) = verified_binary(data, BINARY_SHA) {
        return Ok(path);
    }
    let result = (|| -> io::Result<PathBuf> {
        let archive = TempFile(fetch_archive(&dir, ARCHIVE_SHA, |offset, file| {
            let mut curl = Command::new("/usr/bin/curl");
            curl.args([
                "--disable",
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--tlsv1.2",
                "--connect-timeout",
                "30",
                "--max-redirs",
                "5",
                // Cut a stalled link (under 1 KB/s for 60 s), not a slow one: 123 MB took
                // 671 s at home. One hour is the ceiling; the partial file carries on after it.
                "--speed-limit",
                "1024",
                "--speed-time",
                "60",
                "--max-time",
                "3600",
                "--max-filesize",
                "300000000",
            ]);
            if offset > 0 {
                curl.args(["--continue-at", &offset.to_string()]);
            }
            let status = curl
                .arg(URL)
                .env_clear()
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(Stdio::from(file))
                .status()?;
            match status.code() {
                Some(0) => Ok(()),
                // 33: the server does not do byte ranges.
                Some(33) => Err(io::ErrorKind::Unsupported.into()),
                _ => Err(invalid("runtime download failed")),
            }
        })?);
        install_archive(&dir, &archive.0, ARCHIVE_SHA, BINARY_SHA)
    })();
    if result.is_err() {
        VERIFIED.invalidate_in(None, data, BINARY_SHA);
    }
    result
}

#[cfg(any(target_os = "macos", test))]
fn install_archive(
    dir: &Path,
    archive: &Path,
    archive_sha: &str,
    binary_sha: &str,
) -> io::Result<PathBuf> {
    use std::process::{Command, Stdio};
    let result = (|| -> io::Result<PathBuf> {
        let mut verified_archive = open_verified(archive, archive_sha)?;
        use std::io::{Seek, SeekFrom};
        verified_archive.seek(SeekFrom::Start(0))?;
        let (name, binary) = temporary(dir)?;
        let extracted = TempFile(name);
        let status = Command::new("/usr/bin/tar")
            .args(["-xOz", "-f", "-", "package/claude"])
            .env_clear()
            .stdin(Stdio::from(verified_archive))
            .stderr(Stdio::null())
            .stdout(Stdio::from(binary))
            .status()?;
        if !status.success() {
            return Err(invalid("runtime extraction failed"));
        }
        publish_file(&extracted, dir, binary_sha)
    })();
    if result.is_err() {
        VERIFIED.invalidate_in(None, dir, binary_sha);
    }
    result
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub fn install(_data: &Path) -> io::Result<PathBuf> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Claude runtime is available only for macOS arm64",
    ))
}

#[cfg(target_os = "macos")]
const CORE_ENV: &[&str] = &[
    "HOME", "USER", "LOGNAME", "PATH", "SHELL", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE",
];

#[cfg(target_os = "macos")]
const SIGNATURE_REQUIREMENT: &str = "=anchor apple generic and identifier \"com.anthropic.claude-code\" and certificate leaf[subject.OU] = \"Q6L2SF6YDW\"";

#[cfg(target_os = "macos")]
fn verify_signature(path: &Path, deadline: std::time::Instant) -> io::Result<()> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    if Instant::now() >= deadline {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "auth status timeout",
        ));
    }
    let mut child = Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "-R", SIGNATURE_REQUIREMENT])
        .arg(path)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let result = loop {
        if Instant::now() >= deadline {
            break Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "auth status timeout",
            ));
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break Ok(()),
            Ok(Some(_)) => break Err(invalid("runtime signature mismatch")),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                break Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "signature verification timeout",
                ));
            }
            Err(e) => break Err(e),
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    result
}

/// Only the authentication state is exposed; OS confinement is a gate for PR 4.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct AuthStatus {
    pub logged_in: bool,
}

pub fn auth_status(data: &Path, account: &str) -> io::Result<AuthStatus> {
    auth_status_with(data, account, BINARY_SHA)
}

fn auth_status_with(data: &Path, account: &str, expected: &str) -> io::Result<AuthStatus> {
    auth_status_with_timeout(data, account, expected, std::time::Duration::from_secs(10))
}

fn auth_status_with_timeout(
    data: &Path,
    account: &str,
    expected: &str,
    timeout: std::time::Duration,
) -> io::Result<AuthStatus> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (data, account, expected, timeout);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Claude sandbox requires macOS",
        ))
    }
    #[cfg(target_os = "macos")]
    {
        auth_status_with_cache(
            data,
            account,
            expected,
            timeout,
            Some(&VERIFIED),
            expected == BINARY_SHA,
            verify_signature,
        )
    }
}

#[cfg(all(test, target_os = "macos"))]
fn auth_status_with_verifier(
    data: &Path,
    account: &str,
    expected: &str,
    timeout: std::time::Duration,
    verifier: impl FnOnce(&Path, std::time::Instant) -> io::Result<()>,
) -> io::Result<AuthStatus> {
    auth_status_with_cache(data, account, expected, timeout, None, true, verifier)
}

#[cfg(target_os = "macos")]
fn auth_status_with_cache(
    data: &Path,
    account: &str,
    expected: &str,
    timeout: std::time::Duration,
    cache: Option<&BinaryCache>,
    require_signature: bool,
    verifier: impl FnOnce(&Path, std::time::Instant) -> io::Result<()>,
) -> io::Result<AuthStatus> {
    use std::os::fd::AsRawFd;
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    let mut prepared_canonical = None;
    let result = (|| -> io::Result<AuthStatus> {
        // One budget covers preparation, signature verification and the child status check.
        // Filesystem calls are synchronous and cannot be interrupted mid-call.
        let deadline = Instant::now() + timeout;
        let prepared = prepare_binary_with(
            data,
            expected,
            deadline,
            cache,
            require_signature,
            || {},
            verifier,
        )?;
        let canonical = prepared.canonical().to_path_buf();
        prepared_canonical = Some(canonical.clone());
        let config = account_dir(data, account)?;
        let temp = process_temp(&config)?;
        let home = crate::workspace::folder::account_home(crate::codex::user_id())
            .ok_or_else(|| invalid("account home missing"))?;
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "auth status timeout",
            ));
        }
        let env_home = std::env::var_os("HOME").map(PathBuf::from);
        let mut profile = sandbox::profile(
            &home,
            data,
            &config,
            &canonical,
            &temp.0,
            env_home.as_deref(),
        )?;
        let helper = CredentialHelper::new(data)?;
        helper.allow_in(&mut profile)?;
        prepared.check_unchanged_with(cache)?;
        let mut command = std::process::Command::new("/usr/bin/sandbox-exec");
        command
            .args(["-p", &profile])
            .arg(&canonical)
            .args(["auth", "status", "--json"])
            .env_clear()
            .env("CLAUDE_CONFIG_DIR", &config)
            .env("DISABLE_AUTOUPDATER", "1")
            .current_dir(&config)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped());
        for key in CORE_ENV {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command
            .env("TMPDIR", &temp.0)
            .env("CLAUDE_CODE_TMPDIR", &temp.0)
            .env("HOME", &home)
            .env("PATH", &helper.dir.0);
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "auth status timeout",
            ));
        }
        let mut child = command.spawn()?;
        drop(prepared);
        let result = (|| {
            let mut stdout = child
                .stdout
                .take()
                .ok_or_else(|| invalid("missing stdout"))?;
            let flags = unsafe { libc::fcntl(stdout.as_raw_fd(), libc::F_GETFL) };
            if flags < 0
                || unsafe {
                    libc::fcntl(stdout.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK)
                } < 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut bytes = Vec::new();
            let mut eof = false;
            let status = loop {
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "auth status timeout",
                    ));
                }
                let mut buf = [0u8; 4096];
                loop {
                    match stdout.read(&mut buf) {
                        Ok(0) => {
                            eof = true;
                            break;
                        }
                        Ok(n) => {
                            bytes.extend_from_slice(&buf[..n]);
                            if bytes.len() > 65536 {
                                return Err(invalid("auth status too large"));
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => return Err(e),
                    }
                }
                if let Some(status) = child.try_wait()?
                    && eof
                {
                    break status;
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "auth status timeout",
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            let value: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|_| invalid("invalid auth status"))?;
            let logged_in = value
                .get("loggedIn")
                .and_then(|v| v.as_bool())
                .ok_or_else(|| invalid("missing auth status"))?;
            if status.code() != Some(if logged_in { 0 } else { 1 }) {
                return Err(invalid("auth status exit mismatch"));
            }
            let reported = value
                .get("configDirectory")
                .and_then(|v| v.as_str())
                .ok_or_else(|| invalid("missing account directory"))?;
            if std::fs::canonicalize(reported)? != std::fs::canonicalize(&config)? {
                return Err(invalid("wrong account directory"));
            }
            Ok(AuthStatus { logged_in })
        })();
        let _ = child.kill();
        let _ = child.wait();
        result
    })();
    if result.is_err()
        && let Some(cache) = cache
    {
        cache.invalidate_in(prepared_canonical.as_deref(), data, expected);
    }
    result
}

#[cfg(target_os = "macos")]
struct ProcessTemp(PathBuf);
#[cfg(target_os = "macos")]
impl Drop for ProcessTemp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[cfg(target_os = "macos")]
fn process_temp(account: &Path) -> io::Result<ProcessTemp> {
    for _ in 0..100 {
        let name = format!(
            ".process-{}-{}",
            std::process::id(),
            TEMP.fetch_add(1, Ordering::Relaxed)
        );
        let path = account.join(name);
        match fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => return Ok(ProcessTemp(path)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(invalid("cannot create process temp"))
}

#[cfg(target_os = "macos")]
struct CredentialHelper {
    dir: ProcessTemp,
}

#[cfg(target_os = "macos")]
impl CredentialHelper {
    // Claude falls back to its account-local credentials file only after a Keychain miss.
    const SCRIPT: &[u8] = b"#!/bin/dash\ncase \"$1\" in find-generic-password) exit 44 ;; *) exit 1 ;; esac\n";

    fn new(data: &Path) -> io::Result<Self> {
        use std::io::Write;
        use std::os::unix::ffi::OsStrExt;

        let root = private_dir(data, "helpers")?.canonicalize()?;
        if root.as_os_str().as_bytes().contains(&b':') {
            return Err(invalid("unsafe credential helper PATH"));
        }
        let dir = process_temp(&root)?;
        let mut script = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o500)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dir.0.join("security"))?;
        script.write_all(Self::SCRIPT)?;
        Ok(Self { dir })
    }

    fn allow_in(&self, profile: &mut String) -> io::Result<()> {
        let path = self.dir.0.join("security");
        let file = login::private_file(&path, 0o7777, 0o500)?
            .ok_or_else(|| invalid("missing credential helper"))?;
        let mut script = Vec::new();
        file.take(Self::SCRIPT.len() as u64 + 1)
            .read_to_end(&mut script)?;
        if script != Self::SCRIPT {
            return Err(invalid("unexpected credential helper contents"));
        }
        sandbox::allow_shell_helper(profile, &path)
    }
}

/// An isolated, verified runtime process and its private working directory.
#[cfg(target_os = "macos")]
pub(crate) struct TextProcess {
    child: Option<std::process::Child>,
    cwd: PathBuf,
    /// A folder chat's protected places (the same list that went into its settings); empty for a text chat
    deny: Vec<PathBuf>,
    _temp: ProcessTemp,
    _helper: CredentialHelper,
    /// S26: the file of the owner's notes this process was started with; removed with the process
    _notes: Option<crate::memory::prompt_file::Guard>,
}

#[cfg(target_os = "macos")]
impl TextProcess {
    pub(crate) fn cwd(&self) -> io::Result<PathBuf> {
        Ok(self.cwd.clone())
    }
    pub(crate) fn deny(&self) -> Vec<PathBuf> {
        self.deny.clone()
    }
    pub(crate) fn take_child(&mut self) -> io::Result<std::process::Child> {
        self.child
            .take()
            .ok_or_else(|| invalid("Claude process already taken"))
    }
}

#[cfg(target_os = "macos")]
impl Drop for TextProcess {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let pid = child.id() as libc::pid_t;
            // Keep the child unreaped until the whole owned process group is killed.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn spawn_text(
    data: &Path,
    account: &str,
    model: &str,
    session: &str,
    resume: bool,
    effort: Option<&str>,
    instructions: Option<&str>,
    memory: bool,
) -> io::Result<TextProcess> {
    spawn_text_with_cache(
        data,
        account,
        model,
        session,
        resume,
        None,
        effort,
        instructions,
        memory,
        false,
        BINARY_SHA,
        Some(&VERIFIED),
        true,
        verify_signature,
    )
}

/// S34: a text process for one run: no saved session and no slash commands
#[cfg(target_os = "macos")]
pub(crate) fn spawn_once(data: &Path, account: &str, model: &str, session: &str, effort: Option<&str>, instructions: &str) -> io::Result<TextProcess> {
    spawn_text_with_cache(
        data,
        account,
        model,
        session,
        false,
        None,
        effort,
        Some(instructions),
        false,
        true,
        BINARY_SHA,
        Some(&VERIFIED),
        true,
        verify_signature,
    )
}

/// A folder chat in `folder`, which must be the real path `check_folder` gave (S17 PR 4). The process runs under
/// [`sandbox::folder_profile`] (S17 PR 5: the folder is writable, which a card allows file by file); it fails, and
/// nothing starts, if the profile cannot be built.
#[cfg(target_os = "macos")]
pub(crate) fn spawn_folder(
    data: &Path,
    account: &str,
    model: &str,
    session: &str,
    resume: bool,
    folder: &Path,
    effort: Option<&str>,
    instructions: Option<&str>,
) -> io::Result<TextProcess> {
    spawn_text_with_cache(
        data,
        account,
        model,
        session,
        resume,
        Some(folder),
        effort,
        instructions,
        false,
        false,
        BINARY_SHA,
        Some(&VERIFIED),
        true,
        verify_signature,
    )
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) fn spawn_test_folder(
    data: &Path,
    account: &str,
    model: &str,
    session: &str,
    resume: bool,
    folder: &Path,
    expected: &str,
) -> io::Result<TextProcess> {
    spawn_test_folder_with(data, account, model, session, resume, folder, expected, None)
}

/// [`spawn_test_folder`] with the owner's notes (S26)
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn spawn_test_folder_with(
    data: &Path,
    account: &str,
    model: &str,
    session: &str,
    resume: bool,
    folder: &Path,
    expected: &str,
    instructions: Option<&str>,
) -> io::Result<TextProcess> {
    spawn_text_with_cache(
        data,
        account,
        model,
        session,
        resume,
        Some(folder),
        None,
        instructions,
        false,
        false,
        expected,
        Some(&VERIFIED),
        expected == BINARY_SHA,
        verify_signature,
    )
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) fn spawn_test_text(
    data: &Path,
    account: &str,
    model: &str,
    session: &str,
    resume: bool,
    expected: &str,
) -> io::Result<TextProcess> {
    spawn_test_text_with(data, account, model, session, resume, expected, None)
}

/// [`spawn_test_text`] with the owner's notes (S26)
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn spawn_test_text_with(
    data: &Path,
    account: &str,
    model: &str,
    session: &str,
    resume: bool,
    expected: &str,
    instructions: Option<&str>,
) -> io::Result<TextProcess> {
    spawn_text_with_cache(
        data,
        account,
        model,
        session,
        resume,
        None,
        None,
        instructions,
        false,
        false,
        expected,
        Some(&VERIFIED),
        expected == BINARY_SHA,
        verify_signature,
    )
}

#[cfg(target_os = "macos")]
fn spawn_text_with_cache(
    data: &Path,
    account: &str,
    model: &str,
    session: &str,
    resume: bool,
    folder: Option<&Path>,
    effort: Option<&str>,
    instructions: Option<&str>,
    memory: bool,
    once: bool,
    expected: &str,
    cache: Option<&BinaryCache>,
    require_signature: bool,
    verifier: impl FnOnce(&Path, std::time::Instant) -> io::Result<()>,
) -> io::Result<TextProcess> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut prepared_canonical = None;
    let result = (|| -> io::Result<TextProcess> {
        let prepared = prepare_binary_with(
            data,
            expected,
            std::time::Instant::now() + std::time::Duration::from_secs(10),
            cache,
            require_signature,
            || {},
            verifier,
        )?;
        let canonical = prepared.canonical().to_path_buf();
        prepared_canonical = Some(canonical.clone());
        let config = account_dir(data, account)?;
        let temp = process_temp(&config)?;
        let home = crate::workspace::folder::account_home(crate::codex::user_id())
            .ok_or_else(|| invalid("account home missing"))?;
        let env_home = std::env::var_os("HOME").map(PathBuf::from);
        let (mut profile, mut args, cwd, deny) = match folder {
            None => {
                let mut args = crate::engine::claude::protocol::text_args_with(model, session, resume, effort, memory)
                    .map_err(|_| invalid("invalid Claude model or session"))?;
                if once {
                    args.extend(crate::engine::claude::once::FLAGS.map(String::from)); // S34
                }
                let cwd = chat_cwd(data, account)?;
                let mut profile = sandbox::profile(
                    &home,
                    data,
                    &config,
                    &canonical,
                    &temp.0,
                    env_home.as_deref(),
                )?;
                sandbox::deny_write_dir(&mut profile, &cwd)?;
                (profile, args, cwd, Vec::new())
            }
            Some(folder) => {
                // the settings' deny rules and the app's own judge come from one list
                let deny = folder_paths::deny_list(&home, data, &config)?;
                let args = crate::engine::claude::protocol::folder_args(model, session, resume, &deny, effort)
                    .map_err(|_| invalid("invalid Claude model, session or protected path"))?;
                let mut profile = sandbox::folder_profile(
                    &home,
                    data,
                    &config,
                    &canonical,
                    &temp.0,
                    env_home.as_deref(),
                    folder,
                )?; // the folder is writable, but for `.claude/**`, `.mcp.json` and the banned names; a write needs a card
                (profile, args, folder.to_path_buf(), deny)
            }
        };
        // S26: the owner's notes go in one private file, never on the command line (`ps` shows that). A fresh file for this
        // process; it is removed with the process ([`TextProcess`] drops it) and at the next app start if a crash left it
        let notes = match instructions.filter(|t| !t.is_empty()) {
            Some(text) => Some(crate::memory::prompt_file::Guard(crate::memory::prompt_file::write(&config, text)?)),
            None => None,
        };
        if let Some(file) = &notes {
            args.push("--append-system-prompt-file".to_owned());
            args.push(file.0.to_string_lossy().into_owned());
        }
        let helper = CredentialHelper::new(data)?;
        helper.allow_in(&mut profile)?;
        prepared.check_unchanged_with(cache)?;
        let mut command = Command::new("/usr/bin/sandbox-exec");
        command
            .args(["-p", &profile])
            .arg(&canonical)
            .args(args)
            .env_clear()
            .env("CLAUDE_CONFIG_DIR", &config)
            .env("DISABLE_AUTOUPDATER", "1")
            .env("CLAUDE_AGENT_SDK_DISABLE_BUILTIN_AGENTS", "1")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1") // S26 Q5: with `autoMemoryEnabled: false`, the CLI never keeps its own memory
            .env("CLAUDE_CODE_DISABLE_REFUSAL_FALLBACK", "1") // S37: a refused message never goes to another model by itself
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0);
        // Child-only umask keeps CLI-created transcripts and directories private (0600/0700).
        unsafe {
            command.pre_exec(|| {
                libc::umask(0o077);
                Ok(())
            });
        }
        for key in CORE_ENV {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command
            .env("TMPDIR", &temp.0)
            .env("CLAUDE_CODE_TMPDIR", &temp.0)
            .env("HOME", &home)
            .env("PATH", &helper.dir.0);
        let child = command.spawn()?;
        drop(prepared);
        Ok(TextProcess {
            child: Some(child),
            cwd,
            deny,
            _temp: temp,
            _helper: helper,
            _notes: notes,
        })
    })();
    if result.is_err()
        && let Some(cache) = cache
    {
        cache.invalidate_in(prepared_canonical.as_deref(), data, expected);
    }
    result
}

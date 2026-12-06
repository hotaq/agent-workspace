//! Private, pinned Claude runtime. No search of PATH or installed Claude.
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(test)]
mod tests;

pub const VERSION: &str = "0.3.309";
pub const URL: &str = "https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk-darwin-arm64/-/claude-agent-sdk-darwin-arm64-0.3.309.tgz";
pub const ARCHIVE_SHA: &str = "f9617f96503f735c5d6172648d0829aff391bf8d6b6fe3ad4cc3144e7acedbbe";
pub const BINARY_SHA: &str = "5eadc0009cdcdbc0d06e58110d7b2baf88ced6088b1c33a60a21217fe410619c";
static TEMP: AtomicU64 = AtomicU64::new(0);

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn private_dir(parent: &Path, name: &str) -> io::Result<PathBuf> {
    let parent_meta = fs::symlink_metadata(parent)?;
    if !parent_meta.is_dir() || parent_meta.uid() != unsafe { libc::geteuid() } {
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

fn account_dir(data: &Path, id: &str) -> io::Result<PathBuf> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(invalid("invalid account id"));
    }
    private_dir(&private_dir(data, "accounts")?, id)
}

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

fn open_verified(path: &Path, expected: &str) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    if !file.metadata()?.is_file() || digest(&file)? != expected {
        return Err(invalid("SHA-256 mismatch"));
    }
    Ok(file)
}

fn verified_binary(data: &Path, expected: &str) -> io::Result<PathBuf> {
    let dir = private_dir(data, "runtime")?;
    let path = dir.join("claude");
    let file = open_verified(&path, expected)?;
    if file.metadata()?.mode() & 0o777 != 0o700 {
        return Err(invalid("unsafe executable mode"));
    }
    Ok(path)
}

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

struct TempFile(PathBuf);
impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn publish(mut input: impl Read, dir: &Path, expected: &str) -> io::Result<PathBuf> {
    let (name, mut file) = temporary(dir)?;
    let temp = TempFile(name);
    io::copy(&mut input, &mut file)?;
    file.flush()?;
    drop(file);
    let verified = open_verified(&temp.0, expected)?;
    verified.set_permissions(fs::Permissions::from_mode(0o700))?;
    verified.sync_all()?;
    let destination = dir.join("claude");
    fs::rename(&temp.0, &destination)?;
    File::open(dir)?.sync_all()?;
    Ok(destination)
}

#[cfg(test)]
fn install_bytes(data: &Path, bytes: &[u8], expected: &str) -> io::Result<PathBuf> {
    publish(bytes, &private_dir(data, "runtime")?, expected)
}

/// Download only the pinned macOS arm64 package; verify the archive before extraction and the binary before chmod.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn install(data: &Path) -> io::Result<PathBuf> {
    use std::process::{Command, Stdio};
    let dir = private_dir(data, "runtime")?;
    if let Ok(path) = verified_binary(data, BINARY_SHA) {
        return Ok(path);
    }
    let (name, file) = temporary(&dir)?;
    let archive = TempFile(name);
    let status = Command::new("/usr/bin/curl")
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "600",
            "--max-filesize",
            "300000000",
            URL,
        ])
        .env_clear()
        .stdout(Stdio::from(file))
        .status()?;
    if !status.success() {
        return Err(invalid("runtime download failed"));
    }
    install_archive(&dir, &archive.0, ARCHIVE_SHA, BINARY_SHA)
}

fn install_archive(
    dir: &Path,
    archive: &Path,
    archive_sha: &str,
    binary_sha: &str,
) -> io::Result<PathBuf> {
    use std::process::{Command, Stdio};
    let _verified_archive = open_verified(archive, archive_sha)?;
    let (name, binary) = temporary(dir)?;
    let extracted = TempFile(name);
    let status = Command::new("/usr/bin/tar")
        .args(["-xOzf"])
        .arg(archive)
        .arg("package/claude")
        .env_clear()
        .stdout(Stdio::from(binary))
        .status()?;
    if !status.success() {
        return Err(invalid("runtime extraction failed"));
    }
    let mut binary = open_verified(&extracted.0, binary_sha)?;
    use std::io::{Seek, SeekFrom};
    binary.seek(SeekFrom::Start(0))?;
    publish(binary, dir, binary_sha)
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub fn install(_data: &Path) -> io::Result<PathBuf> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Claude runtime is available only for macOS arm64",
    ))
}

const CORE_ENV: &[&str] = &[
    "HOME", "USER", "LOGNAME", "PATH", "SHELL", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE",
];

/// Inspect this account's CLI login. OS confinement is a gate for PR 4 before connecting to chats.
pub fn auth_status(data: &Path, account: &str) -> io::Result<serde_json::Value> {
    auth_status_with(data, account, BINARY_SHA)
}

fn auth_status_with(data: &Path, account: &str, expected: &str) -> io::Result<serde_json::Value> {
    let binary = verified_binary(data, expected)?;
    let config = account_dir(data, account)?;
    let mut command = std::process::Command::new(binary);
    command
        .args(["auth", "status", "--json"])
        .env_clear()
        .env("CLAUDE_CONFIG_DIR", &config)
        .current_dir(&config);
    for key in CORE_ENV {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    let output = command.output()?;
    // The CLI can return a nonzero code for a signed-out account, with a valid JSON status.
    serde_json::from_slice(&output.stdout).map_err(|_| invalid("invalid Claude auth status"))
}

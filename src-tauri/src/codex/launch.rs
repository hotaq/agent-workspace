//! Executable lookup for macOS GUI launches, which do not have a login shell's PATH.

use super::Abort;
use std::collections::{HashSet, VecDeque};
use std::ffi::{CString, OsStr};
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use std::{fs, os::unix::fs::MetadataExt};

/// How long a node may take to answer `--version` before it is refused and killed. A node that works answers in
/// 5 to 40 ms, but the first run of a file the system has not seen yet (a node just installed or updated) is
/// checked by macOS first: measured on this Mac with a fresh copy of the node@24 install, 530 to 1300 ms idle,
/// up to 2300 ms with 40 busy processes, 750 ms was passed in 2 to 7 runs of 12. 5 s is more than twice the worst
/// of those, so a slow first run is not mistaken for a broken node. Only a node that hangs pays for the wait, and
/// then once per file (the same file listed again, by another name or for another folder, is not tried again,
/// and neither is it by the second start of one chat) and never past the end of the start or its cancel; a node
/// that works never waits (the loop ends as soon as it exits).
const NODE_START_LIMIT: Duration = Duration::from_secs(5);
const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
const CORE_ENV: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "CODEX_HOME",
];

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Launch {
    codex: PathBuf,
    node: Option<(PathBuf, Vec<String>)>,
    shim_node_dir: Option<PathBuf>,
    npm_root: Option<PathBuf>,
}

impl Launch {
    pub(crate) fn command(&self, folder_env: Option<&[(String, String)]>) -> Command {
        let mut command = if let Some((node, options)) = &self.node {
            let mut command = Command::new(node);
            command.args(options).arg(&self.codex);
            command
        } else {
            Command::new(&self.codex)
        };
        command.env_clear();
        if let Some(vars) = folder_env {
            command.envs(vars.iter().map(|(key, value)| (key, value)));
        } else {
            command.env("PATH", SYSTEM_PATH);
            for key in CORE_ENV {
                if let Some(value) = std::env::var_os(key) {
                    command.env(key, value);
                }
            }
        }
        let node_dir = self.shim_node_dir.as_deref().or_else(|| {
            self.node
                .as_ref()
                .and_then(|(node, _)| node_path_directory(node))
        });
        if let Some(dir) = node_dir {
            let base = folder_env
                .and_then(|vars| vars.iter().find(|(key, _)| key == "PATH"))
                .map_or(SYSTEM_PATH, |(_, value)| value.as_str());
            let path = std::env::join_paths(
                std::iter::once(dir.to_owned()).chain(std::env::split_paths(OsStr::new(base))),
            );
            if let Ok(path) = path {
                command.env("PATH", path);
            }
        }
        if let Some(root) = &self.npm_root {
            // codex.js 0.169.0 keeps PATH, sets the package root and replaces
            // manager indicators. This shortcut is for the npm layout.
            command
                .env_remove("CODEX_MANAGED_BY_BUN")
                .env_remove("CODEX_MANAGED_BY_PNPM")
                .env_remove("CODEX_MANAGED_BY_VITE_PLUS")
                .env("CODEX_MANAGED_BY_NPM", "1")
                .env("CODEX_MANAGED_PACKAGE_ROOT", root);
        }
        command
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn local(abort: Abort) -> Option<Launch> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs = std::env::split_paths(&path).collect::<Vec<_>>();
    let homebrew = ["/opt/homebrew/bin", "/usr/local/bin"];
    let mut node_paths = dirs.iter().map(|dir| dir.join("node")).collect::<Vec<_>>();
    node_paths.extend(
        [
            "/opt/homebrew/opt/node@24/bin/node",
            "/usr/local/opt/node@24/bin/node",
        ]
        .map(PathBuf::from),
    );
    node_paths.extend(homebrew.map(|dir| Path::new(dir).join("node")));
    dirs.extend(homebrew.map(PathBuf::from));
    resolve_within(
        &dirs,
        &node_paths,
        crate::codex::user_id(),
        NODE_START_LIMIT,
        abort,
    )
}

fn resolve_within(
    dirs: &[PathBuf],
    node_paths: &[PathBuf],
    uid: u32,
    node_limit: Duration,
    abort: Abort,
) -> Option<Launch> {
    let own = Mutex::new(HashSet::new());
    let rejected = abort.rejected().unwrap_or(&own);
    dirs.iter().find_map(|dir| {
        if abort.hit() {
            return None;
        }
        let codex = trusted_executable(&dir.join("codex"), uid)?;
        let mut first_line = Vec::new();
        BufReader::new(fs::File::open(&codex).ok()?.take(512))
            .read_until(b'\n', &mut first_line)
            .ok()?;
        let shebang = std::str::from_utf8(&first_line)
            .ok()
            .and_then(|line| line.strip_prefix("#!"))
            .unwrap_or_default();
        let words = shebang.split_ascii_whitespace().collect::<Vec<_>>();
        let options = match words.as_slice() {
            ["/usr/bin/env", "node"] => Some(&words[2..]),
            ["/usr/bin/env", "-S", "node", options @ ..] => {
                // Pass simple Node flags verbatim. env -S quoting, escapes and
                // substitutions would need a separate grammar.
                if !first_line.ends_with(b"\n")
                    || options.iter().any(|opt| {
                        !opt.starts_with('-') || opt.contains(['\'', '"', '\\', '$', '#'])
                    })
                {
                    return None;
                }
                Some(options)
            }
            _ => None,
        };
        let node = if let Some(options) = options {
            if let Some(launch) = npm_launch(&codex, uid).ok()? {
                return Some(launch);
            }
            let node = find_node(node_paths, uid, false, node_limit, abort, rejected)?;
            Some((node, options.iter().map(|opt| (*opt).to_owned()).collect()))
        } else {
            None
        };
        let shim_node_dir = if words.as_slice() == ["/bin/sh"] {
            find_node(node_paths, uid, true, node_limit, abort, rejected)
                .and_then(|node| node_path_directory(&node).map(Path::to_owned))
        } else {
            None
        };
        Some(Launch {
            codex,
            node,
            shim_node_dir,
            npm_root: None,
        })
    })
}

/// The first trusted node that starts. A file that did not start (named by its resolved path, so another name for
/// it, or the same name listed again, is the same file) is in `rejected` and is not tried again. Nothing is
/// started once `abort` is hit.
fn find_node(
    paths: &[PathBuf],
    uid: u32,
    for_path: bool,
    limit: Duration,
    abort: Abort,
    rejected: &Mutex<HashSet<PathBuf>>,
) -> Option<PathBuf> {
    paths
        .iter()
        .filter_map(|path| trusted_executable(path, uid))
        .find(|path| {
            if (for_path && node_path_directory(path).is_none())
                || abort.hit()
                || rejected.lock().unwrap().contains(path)
            {
                return false;
            }
            let started = node_starts(path, limit, abort);
            // A node stopped because the start ended is not a bad node.
            if !started && !abort.hit() {
                rejected.lock().unwrap().insert(path.clone());
            }
            started
        })
}

fn node_path_directory(node: &Path) -> Option<&Path> {
    let dir = node.parent()?;
    (node.file_name()? == "node" && std::env::join_paths([dir]).is_ok()).then_some(dir)
}

/// A missing or different layout uses the original launcher. An unsafe file
/// found in the known layout is different: don't let the launcher run it anyway.
fn npm_launch(launcher: &Path, uid: u32) -> Result<Option<Launch>, ()> {
    let Some(root) = launcher.parent().and_then(Path::parent) else {
        return Ok(None);
    };
    if !launcher.ends_with("bin/codex.js") || !root.ends_with("node_modules/@openai/codex") {
        return Ok(None);
    }
    let scope = root.parent().ok_or(())?;
    let modules = scope.parent().ok_or(())?;
    // ponytail: handle the plain npm layout. Let other package managers run
    // their own discovery and set their own management indicators via Node.
    if modules.join(".modules.yaml").exists()
        || root
            .components()
            .any(|part| matches!(part.as_os_str().to_str(), Some(".pnpm" | ".bun")))
        || root
            .ancestors()
            .any(|dir| dir.ends_with("packages") && dir.join("@openai/codex.json").exists())
    {
        return Ok(None);
    }

    if !has_package_manifest(root, crate::codex::CODEX_VERSION, uid)? {
        return Ok(None);
    }

    let (architecture, platform) = match std::env::consts::ARCH {
        "aarch64" => ("aarch64", "arm64"),
        "x86_64" => ("x86_64", "x64"),
        _ => return Ok(None),
    };
    let platform_package = format!("codex-darwin-{platform}");
    let version = format!("{}-darwin-{platform}", crate::codex::CODEX_VERSION);
    let binary = format!("vendor/{architecture}-apple-darwin/bin/codex");
    let mut unsafe_optional = false;
    for package in [
        root.join("node_modules/@openai").join(&platform_package),
        scope.join(&platform_package),
        root.to_owned(),
    ] {
        if package != root {
            match has_package_manifest(&package, &version, uid) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(()) => {
                    unsafe_optional = true;
                    continue;
                }
            }
        }
        let candidate = package.join(&binary);
        match checked_symlinks(&candidate, uid) {
            Ok(resolved) => {
                let codex = checked_executable(resolved, uid).ok_or(())?;
                return Ok(Some(Launch {
                    codex,
                    node: None,
                    shim_node_dir: None,
                    npm_root: Some(root.to_owned()),
                }));
            }
            Err(ErrorKind::NotFound) => {}
            Err(_) => return Err(()),
        }
    }
    // A checked bundled binary can replace an unsafe optional package, but don't
    // send that unsafe package back to Node's package resolver.
    if unsafe_optional { Err(()) } else { Ok(None) }
}

fn has_package_manifest(package: &Path, version: &str, uid: u32) -> Result<bool, ()> {
    let manifest = match checked_symlinks(&package.join("package.json"), uid) {
        Ok(path) => path,
        Err(ErrorKind::NotFound) => return Ok(false),
        Err(_) => return Err(()),
    };
    let metadata = manifest.symlink_metadata().map_err(|_| ())?;
    if !metadata.is_file() || !trusted(&manifest, &metadata, uid) {
        return Err(());
    }
    let mut bytes = Vec::new();
    fs::File::open(manifest)
        .map_err(|_| ())?
        .take(64 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Ok(false);
    };
    Ok(manifest["name"] == "@openai/codex" && manifest["version"] == version)
}

fn node_starts(path: &Path, limit: Duration, abort: Abort) -> bool {
    let Ok(mut child) = Command::new(path)
        .arg("--version")
        .env_clear()
        .env("PATH", SYSTEM_PATH)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline && !abort.hit() => {
                std::thread::sleep(Duration::from_millis(2))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn trusted_executable(path: &Path, uid: u32) -> Option<PathBuf> {
    checked_executable(checked_symlinks(path, uid).ok()?, uid)
}

fn checked_executable(path: PathBuf, uid: u32) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    let file = path.symlink_metadata().ok()?;
    if !file.is_file()
        || file.mode() & 0o111 == 0
        || file.mode() & 0o6000 != 0
        || !trusted(&path, &file, uid)
        || !executable_by_us(&path)
    {
        return None;
    }
    // canonicalize can also change spellings and macOS firmlink paths.
    for dir in path.ancestors().skip(1) {
        let metadata = dir.symlink_metadata().ok()?;
        if !metadata.is_dir() || !trusted(dir, &metadata, uid) {
            return None;
        }
    }
    Some(path)
}

fn checked_symlinks(path: &Path, uid: u32) -> Result<PathBuf, ErrorKind> {
    if !path.is_absolute() {
        return Err(ErrorKind::InvalidInput);
    }
    let mut pending = path
        .components()
        .map(|part| part.as_os_str().to_owned())
        .collect::<VecDeque<_>>();
    let mut resolved = PathBuf::from("/");
    let mut hops = 0;
    while let Some(part) = pending.pop_front() {
        if part == "/" {
            resolved = PathBuf::from("/");
            if !trusted(
                &resolved,
                &resolved.symlink_metadata().map_err(|error| error.kind())?,
                uid,
            ) {
                return Err(ErrorKind::PermissionDenied);
            }
            continue;
        }
        if part == ".." {
            resolved.pop();
            continue;
        }
        let next = resolved.join(part);
        let metadata = next.symlink_metadata().map_err(|error| error.kind())?;
        if metadata.is_symlink() {
            hops += 1;
            if hops > 40 || !trusted_owner(&metadata, uid) || !acl_allows_no_writes(&next) {
                return Err(ErrorKind::PermissionDenied);
            }
            let target = next.read_link().map_err(|error| error.kind())?;
            for part in target.components().rev() {
                pending.push_front(part.as_os_str().to_owned());
            }
        } else {
            if !pending.is_empty() && (!metadata.is_dir() || !trusted(&next, &metadata, uid)) {
                return Err(ErrorKind::PermissionDenied);
            }
            resolved = next;
        }
    }
    Ok(resolved)
}

fn executable_by_us(path: &Path) -> bool {
    unsafe extern "C" {
        fn access(path: *const std::ffi::c_char, mode: std::ffi::c_int) -> std::ffi::c_int;
    }
    // X_OK is 1 on Unix. access uses the real uid, the identity used to check ownership.
    CString::new(path.as_os_str().as_bytes())
        .is_ok_and(|path| unsafe { access(path.as_ptr(), 1) == 0 })
}

fn trusted_owner(metadata: &fs::Metadata, uid: u32) -> bool {
    metadata.uid() == 0 || metadata.uid() == uid
}

fn trusted(path: &Path, metadata: &fs::Metadata, uid: u32) -> bool {
    let mode = metadata.mode();
    // The sticky bit protects existing owned entries in /tmp. macOS administrators
    // (GID 80) can maintain Homebrew directories and are already trusted like root.
    let sticky_directory = metadata.is_dir() && mode & 0o1000 != 0;
    let admin_directory = cfg!(target_os = "macos") && metadata.is_dir() && metadata.gid() == 80;
    trusted_owner(metadata, uid)
        && (mode & 0o002 == 0 || sticky_directory)
        && (mode & 0o020 == 0 || sticky_directory || admin_directory)
        && acl_allows_no_writes(path)
}

#[cfg(not(target_os = "macos"))]
fn acl_allows_no_writes(_: &Path) -> bool {
    true
}

#[cfg(target_os = "macos")]
fn acl_allows_no_writes(path: &Path) -> bool {
    use std::ffi::{c_char, c_int, c_void};
    use std::io::{Error, ErrorKind};
    use std::ptr::null_mut;
    unsafe extern "C" {
        fn acl_get_link_np(path: *const c_char, kind: c_int) -> *mut c_void;
        fn acl_get_entry(acl: *mut c_void, id: c_int, entry: *mut *mut c_void) -> c_int;
        fn acl_get_tag_type(entry: *mut c_void, tag: *mut c_int) -> c_int;
        fn acl_get_permset_mask_np(entry: *mut c_void, mask: *mut u64) -> c_int;
        fn acl_free(acl: *mut c_void) -> c_int;
    }

    const EXTENDED: c_int = 0x100;
    const ALLOW: c_int = 1;
    const DENY: c_int = 2;
    const FIRST: c_int = 0;
    const NEXT: c_int = -1;
    // Darwin sys/acl.h: write/add-file, delete, append/add-directory,
    // delete-child, write attributes, write extended attributes, write ACL, change owner.
    const WRITE_MASK: u64 =
        (1 << 2) | (1 << 4) | (1 << 5) | (1 << 6) | (1 << 8) | (1 << 10) | (1 << 12) | (1 << 13);

    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // The path C string lives across the call. Keep the allocated ACL alive
    // while inspecting entries, then free it exactly once.
    unsafe {
        let acl = acl_get_link_np(path.as_ptr(), EXTENDED);
        if acl.is_null() {
            return Error::last_os_error().kind() == ErrorKind::NotFound;
        }
        let mut id = FIRST;
        let accepted = loop {
            let mut entry = null_mut();
            if acl_get_entry(acl, id, &mut entry) != 0 {
                // Darwin returns EINVAL after the final entry.
                break Error::last_os_error().kind() == ErrorKind::InvalidInput;
            }
            if entry.is_null() {
                break false;
            }
            let mut tag = 0;
            let mut mask = 0;
            if acl_get_tag_type(entry, &mut tag) != 0
                || (tag != ALLOW && tag != DENY)
                || (tag == ALLOW
                    && (acl_get_permset_mask_np(entry, &mut mask) != 0 || mask & WRITE_MASK != 0))
            {
                break false;
            }
            id = NEXT;
        };
        acl_free(acl);
        accepted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex::{CodexError, StartHandle};
    use std::fs;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// `resolve` as the tests need it: a node gets a minute to start, so a slow first run of a fresh file on a
    /// busy machine cannot fail a test that is not about time (the limit itself is tested with `resolve_within`).
    fn resolve(dirs: &[PathBuf], node_paths: &[PathBuf], uid: u32) -> Option<Launch> {
        resolve_within(
            dirs,
            node_paths,
            uid,
            Duration::from_secs(60),
            Abort::default(),
        )
    }

    /// How long `hang.sh` and `hang-counted.sh` sleep. A bound of half of it on a wait means the node was stopped
    /// early; a regression that waits for the node takes all of it. The bounds below are fractions of this and of
    /// the limit a test passes in, never a fixed number of seconds, so a busy machine or CI runner (a first run of
    /// a new file alone can take 2 s) does not fail a test, and a bug that waits a whole limit still does.
    const HUNG: Duration = Duration::from_secs(60);

    /// The most any wait for a hung node may take in a test that has to stop it early.
    const STOPPED_EARLY: Duration = Duration::from_secs(HUNG.as_secs() / 2);

    /// Lines `hang-counted.sh` wrote: how many times it was started (a start that a busy machine stopped before
    /// the first line is not counted, so this is a most, not an exact number).
    fn starts(install: &Install) -> usize {
        fs::read_to_string(install.0.join("probes")).map_or(0, |text| text.lines().count())
    }

    struct Install(PathBuf);

    impl Install {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("thoth-launch-{}-{id}", std::process::id()));
            fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
            Self(dir.canonicalize().unwrap())
        }

        fn executable(&self, name: &str, contents: &[u8]) -> PathBuf {
            let file = self.0.join(name);
            fs::write(&file, contents).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
            file
        }

        /// A script that a test runs (`node_starts`, the shell shim): a hard link to a committed file in
        /// tests/launch, not a script written here and run at once. A thread that forks while a script is still
        /// open for writing hands that open file to its child until the child execs, and running the script
        /// meanwhile fails with "Text file busy" (ETXTBSY, Linux; issue #137). The committed file is never opened
        /// for writing, and a link is a plain file in this directory, so the trust checks see what they saw before.
        /// Never change the mode of a script made here: the link shares its file with every other test. When a
        /// link cannot be made (another disk) or the file is not mode 755, the copy is the old behaviour and can
        /// still meet that race.
        fn script(&self, name: &str, fixture: &str) -> PathBuf {
            let from = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/launch")
                .join(fixture);
            let file = self.0.join(name);
            // A checkout made with umask 002 gives 775, which the trust checks refuse, and a link shares the mode of
            // the committed file, so such a file is copied and fixed instead.
            let linked = fs::hard_link(&from, &file).is_ok()
                && file.metadata().unwrap().permissions().mode() & 0o7777 == 0o755;
            if !linked {
                let _ = fs::remove_file(&file);
                fs::copy(&from, &file).unwrap();
                fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
            }
            file
        }

        fn uid(&self) -> u32 {
            self.0.metadata().unwrap().uid()
        }
    }

    impl Drop for Install {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn package_fixture(install: &Install, name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = install.0.join("node_modules/@openai/codex");
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(
            root.join("package.json"),
            format!(r#"{{"name":"{name}","version":"0.169.0"}}"#),
        )
        .unwrap();
        let launcher = install.executable(
            "node_modules/@openai/codex/bin/codex.js",
            b"#!/usr/bin/env node\n",
        );
        symlink(&launcher, install.0.join("codex")).unwrap();
        let vendor = root.join(format!(
            "vendor/{}-apple-darwin/bin",
            std::env::consts::ARCH
        ));
        (root, launcher, vendor)
    }

    #[test]
    fn official_npm_layout_uses_the_checked_native_binary() {
        let install = Install::new();
        let (root, _launcher, vendor) = package_fixture(&install, "@openai/codex");
        fs::create_dir_all(&vendor).unwrap();
        let native = vendor.join("codex");
        fs::write(&native, b"binary").unwrap();
        fs::set_permissions(&native, fs::Permissions::from_mode(0o755)).unwrap();
        let launch = resolve(std::slice::from_ref(&install.0), &[], install.uid()).unwrap();
        let folder_env = [
            ("PATH".into(), "/usr/bin".into()),
            ("CODEX_MANAGED_BY_PNPM".into(), "1".into()),
        ];
        let command = launch.command(Some(&folder_env));
        assert_eq!(command.get_program(), native.as_os_str());
        let vars = command
            .get_envs()
            .collect::<std::collections::HashMap<_, _>>();
        use std::ffi::OsStr;
        assert_eq!(
            vars[OsStr::new("CODEX_MANAGED_PACKAGE_ROOT")],
            Some(root.as_os_str())
        );
        assert_eq!(
            vars[OsStr::new("CODEX_MANAGED_BY_NPM")],
            Some(OsStr::new("1"))
        );
        assert_eq!(
            vars.get(OsStr::new("CODEX_MANAGED_BY_PNPM"))
                .copied()
                .flatten(),
            None
        );
        assert_eq!(vars[OsStr::new("PATH")], Some(OsStr::new("/usr/bin")));
    }

    #[test]
    fn an_unsafe_official_vendor_path_is_not_retried_through_node() {
        let install = Install::new();
        let (_root, _launcher, vendor) = package_fixture(&install, "@openai/codex");
        fs::create_dir_all(&vendor).unwrap();
        let native = vendor.join("codex");
        fs::write(&native, b"binary").unwrap();
        fs::set_permissions(&native, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&vendor, fs::Permissions::from_mode(0o777)).unwrap();
        let node = install.script("node", "exit0.sh");
        assert_eq!(
            resolve(std::slice::from_ref(&install.0), &[node], install.uid()),
            None
        );
    }

    #[test]
    fn shell_shim_can_find_checked_node_with_a_minimal_path() {
        let install = Install::new();
        install.script("codex", "shim.sh");
        fs::create_dir(install.0.join("node-bin")).unwrap();
        let node = install.script("node-bin/node", "checked-node.sh");
        let launch = resolve(
            std::slice::from_ref(&install.0),
            std::slice::from_ref(&node),
            install.uid(),
        )
        .unwrap();
        let mut command = launch.command(None);
        let (_, path) = command.get_envs().find(|(key, _)| *key == "PATH").unwrap();
        assert_eq!(
            std::env::split_paths(path.unwrap()).next().as_deref(),
            node.parent()
        );
        let output = command.arg("--version").output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"checked node\n");
    }

    #[test]
    fn a_node_that_is_slow_to_start_but_answers_is_chosen() {
        // The first run of a new file can take over a second (see NODE_START_LIMIT); this one takes a second.
        // The limit here is far above it (30 s, not NODE_START_LIMIT): on a busy machine the first run of the
        // new file adds up to a few seconds to that second, and this test is about a slow start being waited for,
        // not about how slow a machine can be. That NODE_START_LIMIT itself is long enough is checked below.
        let install = Install::new();
        install.executable("codex", b"#!/usr/bin/env node\n");
        let node = install.script("node", "slow-start.sh");
        let limit = Duration::from_secs(30);
        let started = Instant::now();
        let launch = resolve_within(
            std::slice::from_ref(&install.0),
            std::slice::from_ref(&node),
            install.uid(),
            limit,
            Abort::default(),
        )
        .unwrap();
        assert_eq!(launch.command(None).get_program(), node.as_os_str());
        // It is waited for, not more: the answer ends the wait, long before the limit.
        assert!(started.elapsed() >= Duration::from_secs(1));
        assert!(started.elapsed() < limit, "{:?}", started.elapsed());
        // Before the limit was raised (750 ms) this node was refused (a slower machine only refuses it more).
        assert!(
            resolve_within(
                std::slice::from_ref(&install.0),
                &[node],
                install.uid(),
                Duration::from_millis(750),
                Abort::default()
            )
            .is_none()
        );
    }

    #[test]
    fn a_node_that_does_not_answer_in_time_is_refused_and_stopped() {
        let install = Install::new();
        install.executable("codex", b"#!/usr/bin/env node\n");
        let node = install.script("node", "hang.sh");
        let limit = Duration::from_millis(300);
        let started = Instant::now();
        let launch = resolve_within(
            std::slice::from_ref(&install.0),
            &[node],
            install.uid(),
            limit,
            Abort::default(),
        );
        let waited = started.elapsed();
        assert!(launch.is_none());
        // The node sleeps for a minute: it was stopped at the limit, not waited for.
        assert!(waited >= limit && waited < STOPPED_EARLY, "{waited:?}");
    }

    #[test]
    fn the_limit_is_long_enough_for_a_first_run_and_short_enough_to_stop_a_hung_node() {
        // slow-start.sh takes a second, and a first run adds up to 2.3 s on a loaded Mac (see NODE_START_LIMIT).
        assert!(NODE_START_LIMIT >= Duration::from_secs(3));
        assert!(NODE_START_LIMIT <= Duration::from_secs(10));
    }

    /// A hung node found under three names (listed twice, and by a symlink) for two folders that have a codex:
    /// it is waited for once.
    #[test]
    fn a_hung_node_listed_three_times_is_waited_for_once() {
        let first = Install::new();
        let second = Install::new();
        for install in [&first, &second] {
            install.executable("codex", b"#!/usr/bin/env node\n");
        }
        let node = first.script("node", "hang-counted.sh");
        let link = first.0.join("node-link");
        symlink(&node, &link).unwrap();
        let limit = Duration::from_millis(500);
        let started = Instant::now();
        let launch = resolve_within(
            &[first.0.clone(), second.0.clone()],
            &[node.clone(), link, node],
            first.uid(),
            limit,
            Abort::default(),
        );
        let waited = started.elapsed();
        assert!(launch.is_none());
        // 3 names x 2 folders used to start the node 6 times and cost 6 limits; now it is 1. The count, not the
        // clock, says so: a busy machine can make one wait long, but cannot make one start into six.
        assert!(waited >= limit, "{waited:?}");
        assert!(starts(&first) <= 1, "started {} times", starts(&first));
        assert_eq!(starts(&second), 0);
    }

    /// The second start of one chat (a folder chat with MCP servers starts twice) does not try again a node the
    /// first start refused.
    #[test]
    fn a_node_refused_by_one_start_is_not_tried_by_the_next_of_the_same_chat() {
        let install = Install::new();
        install.executable("codex", b"#!/usr/bin/env node\n");
        let node = install.script("node", "hang.sh");
        let handle = StartHandle::default();
        let limit = Duration::from_secs(1);
        let far = Instant::now() + Duration::from_secs(60);
        let search = || {
            let started = Instant::now();
            let launch = resolve_within(
                std::slice::from_ref(&install.0),
                std::slice::from_ref(&node),
                install.uid(),
                limit,
                handle.abort(far),
            );
            assert!(launch.is_none());
            started.elapsed()
        };
        assert!(search() >= limit);
        // Trying the node again would wait the whole limit again; skipping it takes the file checks only.
        let second = search();
        assert!(second < limit / 2, "{second:?}");
    }

    /// Cancelling while the search waits for a hung node ends it at once, though `StartHandle::spawn` holds the
    /// handle's lock for the whole search (so `cancel` itself must not wait for the search).
    #[test]
    fn cancelling_during_the_search_stops_it_at_once() {
        let install = Install::new();
        install.executable("codex", b"#!/usr/bin/env node\n");
        let node = install.script("node", "hang.sh");
        let handle = StartHandle::default();
        let started = Instant::now();
        let (result, cancelled_after) = std::thread::scope(|scope| {
            let canceller = scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                handle.cancel();
                started.elapsed()
            });
            let result = handle.spawn(|| {
                // A limit of a minute: only the cancel can end this.
                let launch = resolve_within(
                    std::slice::from_ref(&install.0),
                    std::slice::from_ref(&node),
                    install.uid(),
                    Duration::from_secs(60),
                    handle.abort(Instant::now() + Duration::from_secs(60)),
                );
                assert!(launch.is_none());
                Err(CodexError::Closed)
            });
            (result, canceller.join().unwrap())
        });
        assert!(matches!(result, Err(CodexError::Closed)));
        // Only the cancel can end this before the node's minute is over.
        assert!(started.elapsed() < STOPPED_EARLY, "{:?}", started.elapsed());
        assert!(cancelled_after < STOPPED_EARLY, "{cancelled_after:?}");
    }

    #[test]
    fn a_start_cancelled_before_the_search_starts_no_node() {
        let install = Install::new();
        install.executable("codex", b"#!/usr/bin/env node\n");
        let node = install.script("node", "hang.sh");
        let handle = StartHandle::default();
        handle.cancel();
        let started = Instant::now();
        let launch = resolve_within(
            std::slice::from_ref(&install.0),
            std::slice::from_ref(&node),
            install.uid(),
            Duration::from_secs(60),
            handle.abort(Instant::now() + Duration::from_secs(60)),
        );
        assert!(launch.is_none());
        assert!(started.elapsed() < STOPPED_EARLY, "{:?}", started.elapsed());
    }

    #[test]
    fn the_search_stops_when_the_start_deadline_comes() {
        let install = Install::new();
        install.executable("codex", b"#!/usr/bin/env node\n");
        let node = install.script("node", "hang.sh");
        let started = Instant::now();
        let deadline = started + Duration::from_millis(300);
        let launch = resolve_within(
            std::slice::from_ref(&install.0),
            // Three candidates, none of them a refused one: the deadline, not the limit, ends the search.
            &[
                node.clone(),
                install.script("node2", "hang.sh"),
                install.script("node3", "hang.sh"),
            ],
            install.uid(),
            Duration::from_secs(60),
            StartHandle::default().abort(deadline),
        );
        let waited = started.elapsed();
        assert!(launch.is_none());
        assert!(
            waited >= Duration::from_millis(300) && waited < STOPPED_EARLY,
            "{waited:?}"
        );
    }

    #[test]
    fn incomplete_optional_package_cannot_shadow_the_bundled_binary() {
        let install = Install::new();
        let (_root, _launcher, vendor) = package_fixture(&install, "@openai/codex");
        let arch = std::env::consts::ARCH;
        let suffix = if arch == "aarch64" { "arm64" } else { "x64" };
        let optional = install
            .0
            .join(format!("node_modules/@openai/codex-darwin-{suffix}"));
        let optional_bin = optional.join(format!("vendor/{arch}-apple-darwin/bin"));
        for bin in [&optional_bin, &vendor] {
            fs::create_dir_all(bin).unwrap();
            let executable = bin.join("codex");
            fs::write(&executable, b"binary").unwrap();
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let choose = || {
            resolve(std::slice::from_ref(&install.0), &[], install.uid())
                .unwrap()
                .codex
        };
        assert_eq!(choose(), vendor.join("codex"));
        fs::write(
            optional.join("package.json"),
            format!(r#"{{"name":"@openai/codex","version":"0.169.0-darwin-{suffix}"}}"#),
        )
        .unwrap();
        assert_eq!(choose(), optional_bin.join("codex"));
    }

    #[test]
    fn other_package_names_and_missing_vendor_layouts_keep_the_checked_node_launcher() {
        for name in ["@other/codex", "@openai/codex"] {
            let install = Install::new();
            let (_root, launcher, vendor) = package_fixture(&install, name);
            if name != "@openai/codex" {
                fs::create_dir_all(&vendor).unwrap();
                let native = vendor.join("codex");
                fs::write(&native, b"unedited layout").unwrap();
                fs::set_permissions(&native, fs::Permissions::from_mode(0o755)).unwrap();
            }
            let node = install.script("node", "exit0.sh");
            let launch = resolve(
                std::slice::from_ref(&install.0),
                std::slice::from_ref(&node),
                install.uid(),
            )
            .unwrap();
            let command = launch.command(None);
            assert_eq!(command.get_program(), node.as_os_str());
            assert_eq!(
                command.get_args().collect::<Vec<_>>(),
                [launcher.as_os_str()]
            );
        }
    }

    #[test]
    fn resolves_npm_launcher_and_node_without_shell_path() {
        let install = Install::new();
        let codex = install.executable("codex.js", b"#!/usr/bin/env node\n");
        symlink("codex.js", install.0.join("codex")).unwrap();
        let node = install.script("node24", "exit0.sh");
        let launch = resolve(
            std::slice::from_ref(&install.0),
            std::slice::from_ref(&node),
            install.uid(),
        )
        .unwrap();
        let command = launch.command(None);
        assert_eq!(command.get_program(), node.as_os_str());
        assert_eq!(command.get_args().collect::<Vec<_>>(), [codex.as_os_str()]);
        assert!(
            command
                .get_envs()
                .all(|(key, _)| key == "PATH" || CORE_ENV.iter().any(|allowed| key == *allowed))
        );
    }

    #[test]
    fn skips_a_launcher_in_a_writable_directory() {
        let unsafe_install = Install::new();
        let decoy = unsafe_install.executable("codex", b"decoy");
        fs::set_permissions(&unsafe_install.0, fs::Permissions::from_mode(0o777)).unwrap();
        let linked = Install::new();
        symlink(decoy, linked.0.join("codex")).unwrap();
        let install = Install::new();
        let codex = install.executable("codex", b"binary");
        assert_eq!(
            resolve(&[linked.0.clone(), install.0.clone()], &[], install.uid()),
            Some(Launch {
                codex,
                node: None,
                shim_node_dir: None,
                npm_root: None
            }),
        );
    }

    #[test]
    fn refuses_a_symlink_in_a_writable_path_directory() {
        let install = Install::new();
        let codex = install.executable("codex", b"binary");
        let untrusted = Install::new();
        symlink(codex, untrusted.0.join("codex")).unwrap();
        fs::set_permissions(&untrusted.0, fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(
            resolve(std::slice::from_ref(&untrusted.0), &[], install.uid()),
            None,
        );
    }

    #[test]
    fn refuses_setid_executables() {
        let install = Install::new();
        let codex = install.executable("codex", b"binary");
        for mode in [0o4755, 0o2755] {
            fs::set_permissions(&codex, fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(
                resolve(std::slice::from_ref(&install.0), &[], install.uid()),
                None,
            );
        }
    }

    #[test]
    fn refuses_an_npm_launcher_without_a_trusted_node() {
        let install = Install::new();
        install.executable("codex", b"#!/usr/bin/env node\n");
        let node = install.executable("node", b"node");
        fs::set_permissions(&node, fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(
            resolve(std::slice::from_ref(&install.0), &[node], install.uid()),
            None
        );
    }

    #[test]
    fn env_s_launcher_keeps_node_options_and_skips_a_node_that_cannot_start() {
        let install = Install::new();
        let codex = install.executable("codex", b"#!/usr/bin/env -S node --no-warnings\n");
        let broken = install.script("broken-node", "exit1.sh");
        let usable = install.script("usable-node", "exit0.sh");
        let launch = resolve(
            std::slice::from_ref(&install.0),
            &[broken, usable.clone()],
            install.uid(),
        )
        .unwrap();
        let command = launch.command(None);
        assert_eq!(command.get_program(), usable.as_os_str());
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [std::ffi::OsStr::new("--no-warnings"), codex.as_os_str()],
        );
    }

    #[test]
    fn skips_a_file_this_user_cannot_execute() {
        let install = Install::new();
        if install.uid() == 0 {
            return; // root can execute if any of the execute bits is set
        }
        let file = install.executable("codex", b"not runnable by the owner");
        fs::set_permissions(file, fs::Permissions::from_mode(0o601)).unwrap();
        let fallback = Install::new();
        let codex = fallback.executable("codex", b"binary");
        assert_eq!(
            resolve(&[install.0.clone(), fallback.0.clone()], &[], install.uid()),
            Some(Launch {
                codex,
                node: None,
                shim_node_dir: None,
                npm_root: None
            }),
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn refuses_acl_permission_to_write_a_launcher_or_its_directory() {
        let install = Install::new();
        let codex = install.executable("codex", b"binary");
        let add_acl = |path: &Path, rule: &str| {
            assert!(
                Command::new("/bin/chmod")
                    .args(["+a", rule])
                    .arg(path)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        add_acl(&codex, "group:everyone allow read");
        assert!(trusted_executable(&codex, install.uid()).is_some());
        add_acl(&install.0, "group:everyone allow add_file");
        assert_eq!(trusted_executable(&codex, install.uid()), None);
    }
}

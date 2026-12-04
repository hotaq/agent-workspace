//! Executable lookup for macOS GUI launches, which do not have a login shell's PATH.

use std::path::{Path, PathBuf};
use std::{fs, io::Read, os::unix::fs::MetadataExt, process::Command};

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
    node: Option<PathBuf>,
}

impl Launch {
    pub(crate) fn command(&self) -> Command {
        let mut command = if let Some(node) = &self.node {
            let mut command = Command::new(node);
            command.arg(&self.codex);
            command
        } else {
            Command::new(&self.codex)
        };
        command.env_clear().env("PATH", SYSTEM_PATH);
        for key in CORE_ENV {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn local() -> Option<Launch> {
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
    resolve(&dirs, &node_paths, crate::codex::user_id())
}

fn resolve(dirs: &[PathBuf], node_paths: &[PathBuf], uid: u32) -> Option<Launch> {
    const NPM_SHEBANG: &[u8] = b"#!/usr/bin/env node\n";
    dirs.iter().find_map(|dir| {
        let codex = trusted_executable(&dir.join("codex"), uid)?;
        let mut first_line = [0; NPM_SHEBANG.len()];
        let mut file = fs::File::open(&codex).ok()?;
        let npm = file.read_exact(&mut first_line).is_ok() && first_line == NPM_SHEBANG;
        let node = if npm {
            Some(
                node_paths
                    .iter()
                    .find_map(|path| trusted_executable(path, uid))?,
            )
        } else {
            None
        };
        Some(Launch { codex, node })
    })
}

fn trusted_executable(path: &Path, uid: u32) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let path = path.canonicalize().ok()?;
    let file = path.symlink_metadata().ok()?;
    if !file.is_file() || file.mode() & 0o111 == 0 || !trusted(&file, uid) {
        return None;
    }
    // Check the resolved chain so a symlink cannot send us to a binary another user can replace.
    for dir in path.ancestors().skip(1) {
        let metadata = dir.symlink_metadata().ok()?;
        if !metadata.is_dir() || !trusted(&metadata, uid) {
            return None;
        }
    }
    Some(path)
}

fn trusted(metadata: &fs::Metadata, uid: u32) -> bool {
    let mode = metadata.mode();
    // The sticky bit protects existing owned entries in /tmp. macOS administrators
    // (GID 80) can maintain Homebrew directories and are already trusted like root.
    let sticky_directory = metadata.is_dir() && mode & 0o1000 != 0;
    let admin_directory = cfg!(target_os = "macos") && metadata.is_dir() && metadata.gid() == 80;
    (metadata.uid() == 0 || metadata.uid() == uid)
        && (mode & 0o002 == 0 || sticky_directory)
        && (mode & 0o020 == 0 || sticky_directory || admin_directory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
    use std::sync::atomic::{AtomicU32, Ordering};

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

        fn uid(&self) -> u32 {
            self.0.metadata().unwrap().uid()
        }
    }

    impl Drop for Install {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn resolves_npm_launcher_and_node_without_shell_path() {
        let install = Install::new();
        let codex = install.executable("codex.js", b"#!/usr/bin/env node\n");
        symlink("codex.js", install.0.join("codex")).unwrap();
        let node = install.executable("node24", b"node");
        let launch = resolve(
            std::slice::from_ref(&install.0),
            std::slice::from_ref(&node),
            install.uid(),
        )
        .unwrap();
        let command = launch.command();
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
            Some(Launch { codex, node: None }),
        );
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
}

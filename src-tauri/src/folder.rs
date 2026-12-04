//! Checks a selected workspace folder before the engine uses it (S10, security rule 3).

use std::env;
use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const SYSTEM_FOLDERS: [&str; 13] = [
    "/System",
    "/Library",
    "/Applications",
    "/private",
    "/etc",
    "/var",
    "/usr",
    "/bin",
    "/sbin",
    "/opt",
    "/dev",
    "/cores",
    "/Volumes",
];

#[derive(Debug, PartialEq, Eq)]
pub struct CanonicalFolder(PathBuf);

impl CanonicalFolder {
    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderRefusal {
    CannotCheck,
    NotDirectory,
    Symlink,
    NotOwned,
    RootOrHome,
    HiddenHome,
    HomeSystem,
    AppData,
    Temporary,
    System,
}

impl std::fmt::Display for FolderRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::CannotCheck => "This folder couldn't be checked.",
            Self::NotDirectory => "Choose a folder.",
            Self::Symlink => "Symbolic links can't be used as a work folder.",
            Self::NotOwned => "Choose a folder you own.",
            Self::RootOrHome => "Your home folder and folders above it can't be used.",
            Self::HiddenHome => "Hidden folders in your home folder can't be used.",
            Self::HomeSystem => "Library and Applications in your home folder can't be used.",
            Self::AppData => "The app's data folders and their parents can't be used.",
            Self::Temporary => "System temporary folders can't be used.",
            Self::System => "System folders can't be used.",
        })
    }
}

impl std::error::Error for FolderRefusal {}

/// Checks the path for the current user. Supply the app's trusted data and chats paths.
/// Check again on open and resume: this describes the folder at the time of validation.
pub fn check_folder(
    path: &Path,
    app_data: &Path,
    chats: &Path,
) -> Result<CanonicalFolder, FolderRefusal> {
    let home = env::home_dir().ok_or(FolderRefusal::CannotCheck)?;
    let tmpdir = env::var_os("TMPDIR")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    let temp = Path::new("/tmp");
    check_folder_with(
        path,
        uid(),
        Roots {
            home: &home,
            app_data,
            chats,
            temporary: &[temp, tmpdir.as_deref().unwrap_or(temp)],
            system: &SYSTEM_FOLDERS.map(Path::new),
        },
    )
}

fn uid() -> u32 {
    // SAFETY: POSIX getuid takes no pointers and cannot fail.
    unsafe { libc::getuid() }
}

struct Roots<'a> {
    home: &'a Path,
    app_data: &'a Path,
    chats: &'a Path,
    temporary: &'a [&'a Path],
    system: &'a [&'a Path],
}

fn check_folder_with(
    path: &Path,
    uid: u32,
    roots: Roots<'_>,
) -> Result<CanonicalFolder, FolderRefusal> {
    use FolderRefusal::*;

    // A trailing slash or /. would make lstat follow a link. Keep .. for the filesystem.
    let path = path.components().collect::<PathBuf>();
    let original = fs::symlink_metadata(&path).map_err(|_| CannotCheck)?;
    if original.file_type().is_symlink() {
        return Err(Symlink);
    }
    if !original.is_dir() {
        return Err(NotDirectory);
    }
    let folder = canonicalize(&path).map_err(|_| CannotCheck)?;
    let resolved = fs::symlink_metadata(&folder).map_err(|_| CannotCheck)?;
    if !resolved.is_dir() || !same_file(&original, &resolved) {
        return Err(CannotCheck);
    }
    let home = canonicalize(roots.home).map_err(|_| CannotCheck)?;
    if home.starts_with(&folder) {
        return Err(RootOrHome);
    }

    let library = home.join("Library");
    let applications = home.join("Applications");
    let protected_folders: [(&[&Path], FolderRefusal); 4] = [
        (&[&library, &applications], HomeSystem),
        (&[roots.app_data, roots.chats], AppData),
        (roots.temporary, Temporary),
        (roots.system, System),
    ];
    for (protected, reason) in protected_folders {
        for path in protected {
            let path = protected_path(path).map_err(|_| CannotCheck)?;
            if overlaps(&folder, &path) {
                return Err(reason);
            }
        }
    }

    // Hidden home directories can also be links to directories elsewhere.
    for entry in fs::read_dir(&home).map_err(|_| CannotCheck)? {
        let entry = entry.map_err(|_| CannotCheck)?;
        if !entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let path = entry.path();
        match fs::metadata(&path) {
            Ok(meta) if meta.is_dir() => {
                if overlaps(&folder, &canonicalize(&path).map_err(|_| CannotCheck)?) {
                    return Err(HiddenHome);
                }
            }
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err(CannotCheck),
        }
    }

    if resolved.uid() != uid {
        return Err(NotOwned);
    }
    Ok(CanonicalFolder(folder))
}

fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

fn same_file(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev() && a.ino() == b.ino()
}

fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    let path = fs::canonicalize(path)?;
    #[cfg(target_os = "macos")]
    if let Ok(suffix) = path.strip_prefix("/System/Volumes/Data")
        && !suffix.as_os_str().is_empty()
        && let Ok(primary) = fs::canonicalize(Path::new("/").join(suffix))
        && let Ok(meta) = fs::metadata(&primary)
        && same_file(&fs::metadata(&path)?, &meta)
    {
        // realpath retains the Data spelling. Use the root spelling when both name the same inode.
        return Ok(primary);
    }
    Ok(path)
}

// The app's data folder may not exist yet. Resolve the existing parent so it is still protected.
fn protected_path(path: &Path) -> io::Result<PathBuf> {
    match canonicalize(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => {
            let Some((parent, name)) = path.parent().zip(path.file_name()) else {
                return Err(err);
            };
            Ok(protected_path(parent)?.join(name))
        }
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, symlink};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("aw-folder-{}-{n}", std::process::id()));
            fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
            Self(canonicalize(&path).unwrap())
        }

        fn dir(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(&path).unwrap();
            path
        }

        fn check(&self, path: &Path) -> Result<CanonicalFolder, FolderRefusal> {
            self.check_as(path, uid())
        }

        fn check_as(&self, path: &Path, owner: u32) -> Result<CanonicalFolder, FolderRefusal> {
            check_folder_with(
                path,
                owner,
                Roots {
                    home: &self.0.join("home"),
                    app_data: &self.0.join("app/data"),
                    chats: &self.0.join("chat-store/chats"),
                    temporary: &[&self.0.join("tmp"), &self.0.join("env-temp")],
                    system: &[&self.0.join("System")],
                },
            )
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn projects_and_unicode_are_allowed_and_dot_dot_is_resolved() {
        let f = Fixture::new();
        let ordinary = f.dir("home/Projects/x");
        let unicode = f.dir("home/Projects/สมุด");
        for path in [&ordinary, &unicode, &ordinary.join("../สมุด")] {
            let expected = canonicalize(path).unwrap();
            assert_eq!(f.check(path).unwrap().as_path(), expected);
        }
        assert_eq!(
            f.check(&ordinary.join("..").join("..")),
            Err(FolderRefusal::RootOrHome)
        );
        assert_eq!(
            f.check_as(&ordinary, uid() ^ 1),
            Err(FolderRefusal::NotOwned)
        );
    }

    #[test]
    fn refuses_files_and_symbolic_links() {
        let f = Fixture::new();
        let allowed = f.dir("home/Projects");
        let hidden = f.dir("home/.config/child");
        let file = allowed.join("file");
        fs::write(&file, "").unwrap();
        assert_eq!(f.check(&file), Err(FolderRefusal::NotDirectory));

        let alias = allowed.join("alias");
        symlink(hidden.parent().unwrap(), &alias).unwrap();
        for path in [&alias, &alias.join("."), &allowed.join("alias/")] {
            assert_eq!(f.check(path), Err(FolderRefusal::Symlink));
        }
        assert_eq!(
            f.check(&alias.join("child")),
            Err(FolderRefusal::HiddenHome)
        );
        assert_eq!(
            f.check(&allowed.join("missing")),
            Err(FolderRefusal::CannotCheck)
        );
    }

    #[test]
    fn refuses_the_home_root_and_ancestors() {
        let f = Fixture::new();
        let home = f.dir("home");
        for path in [home.as_path(), &f.0, Path::new("/")] {
            assert_eq!(f.check(path), Err(FolderRefusal::RootOrHome));
        }
    }

    #[test]
    fn refuses_protected_folders_and_their_children() {
        let f = Fixture::new();
        for (name, reason) in [
            ("home/.config", FolderRefusal::HiddenHome),
            ("home/.อีกชื่อ", FolderRefusal::HiddenHome),
            ("home/Library", FolderRefusal::HomeSystem),
            ("home/Applications", FolderRefusal::HomeSystem),
            ("app/data", FolderRefusal::AppData),
            ("chat-store/chats", FolderRefusal::AppData),
            ("tmp", FolderRefusal::Temporary),
            ("env-temp", FolderRefusal::Temporary),
            ("System", FolderRefusal::System),
        ] {
            let child = f.dir(&format!("{name}/child"));
            assert_eq!(f.check(child.parent().unwrap()), Err(reason), "{name}");
            assert_eq!(f.check(&child), Err(reason), "{name}/child");
            assert_eq!(
                f.check(&child.join("../child")),
                Err(reason),
                "{name}/child"
            );
        }
    }

    #[test]
    fn refuses_ancestors_even_before_protected_folders_are_created() {
        let f = Fixture::new();
        f.dir("home");
        for name in ["app", "chat-store"] {
            assert_eq!(f.check(&f.dir(name)), Err(FolderRefusal::AppData));
        }
        for name in ["home/Applications-work", "Systematic", "tmp-project"] {
            assert!(f.check(&f.dir(name)).is_ok(), "{name}");
        }
    }

    #[test]
    fn protects_the_target_of_a_hidden_home_folder() {
        let f = Fixture::new();
        let target = f.dir("home/Projects/settings/sub");
        symlink(target.parent().unwrap(), f.0.join("home/.settings")).unwrap();
        assert_eq!(f.check(&target), Err(FolderRefusal::HiddenHome));
        assert_eq!(
            f.check(&f.0.join("home/Projects")),
            Err(FolderRefusal::HiddenHome)
        );
    }

    #[test]
    fn public_check_refuses_the_system_temp_directory() {
        let temp = canonicalize(Path::new("/tmp")).unwrap();
        // A sibling keeps the app-data rule from also applying to the temp directory.
        let app_data = temp.with_file_name("aw-test-app-data");
        assert_eq!(
            check_folder(&temp, &app_data, &app_data.join("chats")),
            Err(FolderRefusal::Temporary)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn firmlink_resolves_to_the_same_protected_folder() {
        let f = Fixture::new();
        let child = f.dir("home/.config/child");
        if !child.starts_with("/private") && !child.starts_with("/Users") {
            return; // This Mac's test temp folder is on a different volume.
        }
        let alias = Path::new("/System/Volumes/Data").join(child.strip_prefix("/").unwrap());
        assert_eq!(canonicalize(&alias).unwrap(), child);
        assert_eq!(f.check(&alias), Err(FolderRefusal::HiddenHome));

        let project = f.dir("home/Projects/x");
        let alias = Path::new("/System/Volumes/Data").join(project.strip_prefix("/").unwrap());
        assert_eq!(f.check(&alias).unwrap().as_path(), project);
    }
}

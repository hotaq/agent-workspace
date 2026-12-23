//! Checks a selected workspace folder before the engine uses it (S10, security rule 3).

use crate::codex::user_id;
use std::env;
use std::ffi::{CStr, OsStr};
use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::ptr;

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
    /// Nothing is at the path (NotFound only; any other failure to look is `CannotCheck`)
    Missing,
    NotDirectory,
    Symlink,
    NotOwned,
    RootOrHome,
    HiddenHome,
    HomeSystem,
    AppData,
    Temporary,
    System,
    /// I102: not about the chosen folder: a folder the guard keeps from Codex has a name Codex would read as a pattern
    PrivateName,
    /// The chosen folder's path has a character Codex reads as a pattern (Codex only)
    PatternName,
}

impl std::fmt::Display for FolderRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::CannotCheck => "This folder couldn't be checked.",
            Self::Missing => "This folder can't be found.",
            Self::NotDirectory => "Choose a folder.",
            Self::Symlink => "Symbolic links can't be used as a work folder.",
            Self::NotOwned => "Choose a folder you own.",
            Self::RootOrHome => "Your home folder and folders above it can't be used.",
            Self::HiddenHome => "Hidden folders in your home folder can't be used.",
            Self::HomeSystem => "Library and Applications in your home folder can't be used.",
            Self::AppData => {
                "The app's data folders, their parents and their subfolders can't be used."
            }
            Self::Temporary => "System temporary folders can't be used.",
            Self::System => "System folders can't be used.",
            Self::PrivateName => "Codex can't start here: a private folder in your home folder has a name Thoth can't protect.",
            Self::PatternName => "Codex can't work in a folder whose path has [ ] * ? { } or \\. Rename it, or choose another folder.",
        })
    }
}

impl FolderRefusal {
    /// A stable name for the screen, which has the words (`ErrorPayload.why`)
    pub fn code(self) -> &'static str {
        match self {
            Self::CannotCheck => "cannot_check",
            Self::Missing => "missing",
            Self::NotDirectory => "not_directory",
            Self::Symlink => "symlink",
            Self::NotOwned => "not_owned",
            Self::RootOrHome => "root_or_home",
            Self::HiddenHome => "hidden_home",
            Self::HomeSystem => "home_system",
            Self::AppData => "app_data",
            Self::Temporary => "temporary",
            Self::System => "system",
            Self::PrivateName => "private_name",
            Self::PatternName => "pattern_name",
        }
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
    let uid = user_id();
    let home = account_home(uid).ok_or(FolderRefusal::CannotCheck)?;
    let tmpdir = env::var_os("TMPDIR")
        .filter(|p| !p.is_empty())
        .map(std::path::absolute)
        .transpose()
        .map_err(|_| FolderRefusal::CannotCheck)?;
    let temp = Path::new("/tmp");
    check_folder_with(
        path,
        uid,
        Roots {
            home: &home,
            app_data,
            chats,
            temporary: &[temp, tmpdir.as_deref().unwrap_or(temp)],
            system: &SYSTEM_FOLDERS.map(Path::new),
        },
    )
}

pub(crate) fn account_home(uid: u32) -> Option<PathBuf> {
    let mut buf = vec![0_u8; 4096];
    loop {
        let mut account = MaybeUninit::<libc::passwd>::uninit();
        let mut result = ptr::null_mut();
        // SAFETY: All out pointers refer to writable storage for the sizes given.
        let status = unsafe {
            libc::getpwuid_r(
                uid,
                account.as_mut_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut result,
            )
        };
        if status == libc::ERANGE && buf.len() < 1024 * 1024 {
            buf.resize(buf.len() * 2, 0);
            continue;
        }
        if status != 0 || result.is_null() {
            return None;
        }
        // SAFETY: A successful lookup with a non-null result initialized account.
        let account = unsafe { account.assume_init() };
        if account.pw_uid != uid || account.pw_dir.is_null() {
            return None;
        }
        // SAFETY: pw_dir names a NUL-terminated string in buf, which remains live while copied.
        let bytes = unsafe { CStr::from_ptr(account.pw_dir) }.to_bytes();
        let path = Path::new(OsStr::from_bytes(bytes));
        return path.is_absolute().then(|| path.to_owned());
    }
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
    let original = fs::symlink_metadata(&path).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { Missing } else { CannotCheck })?;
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
    if let Ok(relative) = folder.strip_prefix(&home)
        && let Some(first) = relative.components().next()
        && is_hidden(first.as_os_str())
    {
        return Err(HiddenHome);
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
        if !is_hidden(&entry.file_name())
            || !entry.file_type().map_err(|_| CannotCheck)?.is_symlink()
        {
            continue;
        }
        let link = entry.path();
        let target = match canonicalize(&link) {
            Ok(target) => target,
            Err(err)
                if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
                    || err.raw_os_error() == Some(libc::ELOOP) =>
            {
                continue;
            }
            Err(err) if err.kind() == ErrorKind::PermissionDenied => {
                let target = home.join(fs::read_link(&link).map_err(|_| CannotCheck)?);
                if overlaps(&folder, &lexical_path(&target)) {
                    return Err(HiddenHome);
                }
                continue;
            }
            Err(_) => return Err(CannotCheck),
        };
        if overlaps(&folder, &target) && fs::metadata(&target).map_err(|_| CannotCheck)?.is_dir() {
            return Err(HiddenHome);
        }
    }

    if resolved.uid() != uid {
        return Err(NotOwned);
    }
    Ok(CanonicalFolder(folder))
}

fn is_hidden(name: &OsStr) -> bool {
    name.as_bytes().starts_with(b".")
}

fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

// Only for the target string of a hidden link that the filesystem could not resolve.
fn lexical_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        if component == Component::ParentDir {
            normalized.pop();
        } else {
            normalized.push(component.as_os_str());
        }
    }
    normalized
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
            self.check_as(path, user_id())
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
            f.check_as(&ordinary, user_id() ^ 1),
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
        // not there is said as such; any other failure to look (here: a file on the way) is not
        assert_eq!(
            f.check(&allowed.join("missing")),
            Err(FolderRefusal::Missing)
        );
        assert_eq!(f.check(&file.join("inner")), Err(FolderRefusal::CannotCheck));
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
            ("app/data/notes", FolderRefusal::AppData), // S18 B3: the vault, `access.json`, `transcripts`
            ("app/data/transcripts", FolderRefusal::AppData),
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
    fn broken_hidden_links_do_not_block_an_unrelated_project() {
        let f = Fixture::new();
        let project = f.dir("home/Projects/x");
        symlink(".loop", f.0.join("home/.loop")).unwrap();
        symlink("missing", f.0.join("home/.missing")).unwrap();
        assert!(f.check(&project).is_ok());
    }

    #[test]
    fn an_unreadable_hidden_link_only_blocks_overlapping_folders() {
        use std::os::unix::fs::PermissionsExt;

        if user_id() == 0 {
            return; // Root can traverse mode 000 directories.
        }
        let f = Fixture::new();
        let unrelated = f.dir("work/project");
        let protected = f.dir("work/reserved");
        let locked = f.dir("work/reserved/locked");
        f.dir("work/reserved/locked/child");
        let alias = f.dir("home").join(".blocked");
        symlink("../work/project/../reserved/locked/child", &alias).unwrap();

        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let denied = canonicalize(&alias);
        let separate = f.check(&unrelated);
        let overlapping = f.check(&protected);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();

        assert_eq!(denied.unwrap_err().kind(), ErrorKind::PermissionDenied);
        assert!(separate.is_ok());
        assert_eq!(overlapping, Err(FolderRefusal::HiddenHome));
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

    #[test]
    fn account_home_is_independent_of_home_environment() {
        const EXPECTED: &str = "AW_TEST_ACCOUNT_HOME";
        // Only the child receives a different HOME; the parallel test process keeps its environment.
        if let Some(expected) = env::var_os(EXPECTED) {
            assert!(account_home(user_id()).as_deref() == Some(Path::new(&expected)));
            return;
        }
        let f = Fixture::new();
        let home = account_home(user_id()).expect("an account home for the test user");
        let alternate = f.dir("home");
        assert_ne!(alternate, home);
        let result = std::process::Command::new(env::current_exe().unwrap())
            .arg("account_home_is_independent_of_home_environment")
            .env("HOME", alternate)
            .env(EXPECTED, home)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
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

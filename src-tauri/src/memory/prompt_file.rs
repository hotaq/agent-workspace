//! S26 (Security L1): the notes sent to a Claude chat live in one private file, because the CLI takes a system prompt
//! from a file (`--append-system-prompt-file`) and an argument would show the notes in `ps`. The file is made fresh for
//! each process start, in a private folder inside the account folder: a random name, `O_CREAT|O_EXCL|O_NOFOLLOW`,
//! mode 0600, never written again, removed when the process ends, and every file left in the folder is swept at app
//! start. Nothing here reads `~/.claude`.

use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The private folder (0700) inside the account folder
pub const DIR: &str = "memory-prompt";

/// A new file with `text` in the account folder's [`DIR`]; its path. The folder must be this user's and 0700 (checked
/// by `private_dir`), the name is random and never reused (`O_EXCL`), a link there is never followed
pub fn write(account_dir: &Path, text: &str) -> io::Result<PathBuf> {
    let dir = crate::runtime::private_dir(account_dir, DIR)?;
    let mut random = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut random)?;
    let name: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let path = dir.join(format!("{name}.md"));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&path)?;
    let done = file.set_permissions(std::fs::Permissions::from_mode(0o600)).and_then(|()| file.write_all(text.as_bytes()));
    if let Err(e) = done {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path)
}

/// Removes the file when its process has ended (missing is fine)
pub fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// The file of one process: gone when this is dropped, with the process
pub struct Guard(pub PathBuf);

impl Drop for Guard {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// App start: removes every file left in the folder (a crash leaves one). Only names are removed, never what a link
/// points to; folders are left alone. How many were removed. A missing folder is none
pub fn sweep(account_dir: &Path) -> usize {
    if !account_dir.join(DIR).is_dir() {
        return 0; // nothing was ever written: do not make the folder only to sweep it
    }
    let Ok(dir) = crate::runtime::private_dir(account_dir, DIR) else { return 0 };
    let Ok(entries) = std::fs::read_dir(&dir) else { return 0 };
    entries.flatten().filter(|e| e.file_type().is_ok_and(|t| !t.is_dir()) && std::fs::remove_file(e.path()).is_ok()).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!("aw-promptfile-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700)).unwrap();
            Self(std::fs::canonicalize(&p).unwrap())
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_file_is_private_random_new_and_inside_the_account_folder() {
        let t = Tmp::new();
        let a = write(&t.0, "note one").unwrap();
        let b = write(&t.0, "note two").unwrap();
        assert_ne!(a, b, "a name is never reused");
        for (p, text) in [(&a, "note one"), (&b, "note two")] {
            assert_eq!(p.parent().unwrap(), t.0.join(DIR));
            assert!(p.starts_with(&t.0), "inside the account folder, which the sandbox and the deny list already cover");
            let m = std::fs::metadata(p).unwrap();
            assert_eq!(m.mode() & 0o777, 0o600);
            assert_eq!(std::fs::read_to_string(p).unwrap(), text);
            let name = p.file_stem().unwrap().to_str().unwrap();
            assert!(name.len() == 32 && name.bytes().all(|c| c.is_ascii_hexdigit()), "{name}");
            assert!(!name.contains("note"), "the name tells nothing");
        }
        assert_eq!(std::fs::metadata(t.0.join(DIR)).unwrap().mode() & 0o777, 0o700);
    }

    #[test]
    fn a_planted_link_or_folder_is_refused_and_a_link_is_never_followed() {
        let t = Tmp::new();
        // the private folder is a link: refused, nothing written to its target
        let target = t.0.join("target");
        std::fs::create_dir(&target).unwrap();
        std::os::unix::fs::symlink(&target, t.0.join(DIR)).unwrap();
        assert!(write(&t.0, "x").is_err());
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
        // the folder is open to others: refused
        std::fs::remove_file(t.0.join(DIR)).unwrap();
        std::fs::create_dir(t.0.join(DIR)).unwrap();
        std::fs::set_permissions(t.0.join(DIR), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(write(&t.0, "x").is_err());
    }

    #[test]
    fn sweep_removes_files_and_link_names_only() {
        let t = Tmp::new();
        assert_eq!(sweep(&t.0), 0, "no folder yet");
        let a = write(&t.0, "a").unwrap();
        let precious = t.0.join("precious.txt");
        std::fs::write(&precious, "keep").unwrap();
        std::os::unix::fs::symlink(&precious, t.0.join(DIR).join("link.md")).unwrap();
        std::fs::create_dir(t.0.join(DIR).join("sub")).unwrap();
        assert_eq!(sweep(&t.0), 2);
        assert!(!a.exists() && !t.0.join(DIR).join("link.md").exists());
        assert_eq!(std::fs::read_to_string(&precious).unwrap(), "keep", "what a link points to is left");
        assert!(t.0.join(DIR).join("sub").is_dir());
        let b = write(&t.0, "b").unwrap();
        remove(&b);
        remove(&b);
        assert!(!b.exists());
    }
}

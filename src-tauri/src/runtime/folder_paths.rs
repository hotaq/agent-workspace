//! S17 PR 3: where a Claude tool path points, judged in Rust (Approach 6). Advisory: it says when to show a card or
//! decline. It has the usual time-of-check gap; the wall is the Seatbelt profile (`folder_profile`).
#![cfg_attr(not(test), allow(dead_code))] // wired in S17 PR 4

use crate::workspace::{under_folded, HOME_DENY};
use std::io;
use std::path::{Component, Path, PathBuf};

use super::sandbox::resolved;

/// The real path `raw` leads to, or `None` for anything odd (fail closed). Relative paths start in `folder`.
/// Every step is checked on disk, so `link/../x` is judged as the OS would, not as text. A part that does not exist yet
/// (a new file) is added as it is; after it, `..` and any error are refused. `~` is never expanded: refused.
fn resolve(folder: &Path, raw: &str) -> Option<PathBuf> {
    if !folder.is_absolute() || raw.is_empty() || raw.contains('\0') || raw.starts_with('~') {
        return None;
    }
    let path = Path::new(raw);
    let mut at = if path.is_absolute() { PathBuf::from("/") } else { folder.to_owned() };
    let mut missing = false;
    for part in path.components() {
        match part {
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir if missing || !at.is_dir() => return None,
            Component::ParentDir => {
                at.pop();
            }
            Component::Normal(name) => {
                at.push(name);
                if !missing {
                    match std::fs::symlink_metadata(&at) {
                        Ok(_) => at = std::fs::canonicalize(&at).ok()?, // links and firmlinks resolved; dangling: refused
                        Err(e) if e.kind() == io::ErrorKind::NotFound => missing = true,
                        Err(_) => return None,
                    }
                }
            }
            Component::Prefix(_) => return None,
        }
    }
    Some(at)
}

/// The real path of `raw` when it is `folder` or lies under it (compared without case, as APFS does), else `None`.
/// `folder` must come from `check_folder` (canonical); any other form can only make the answer `None`.
pub(super) fn tool_path_inside(folder: &Path, raw: &str) -> Option<PathBuf> {
    resolve(folder, raw).filter(|real| under_folded(real, folder))
}

/// What a tool never reaches, whatever the card says: the account dir, the data dir, `.claude.json` and every
/// `HOME_DENY` path, as written and as resolved
pub(super) fn deny_list(home: &Path, data: &Path, account: &Path) -> io::Result<Vec<PathBuf>> {
    let home = std::fs::canonicalize(home)?;
    let mut list = vec![std::fs::canonicalize(data)?, std::fs::canonicalize(account)?, home.join(".claude.json")];
    list.extend(HOME_DENY.iter().map(|name| home.join(name)));
    for path in list.clone() {
        list.push(resolved(&path)?);
    }
    Ok(list)
}

/// True when `raw` leads to or under a path of `deny` (see [`deny_list`]): decline with no card. A path that cannot be
/// resolved is not "denied" here; it is also never inside, so it is declined as outside.
pub(super) fn denied_at_once(folder: &Path, deny: &[PathBuf], raw: &str) -> bool {
    resolve(folder, raw).is_some_and(|real| deny.iter().any(|d| under_folded(&real, d)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    struct Tree {
        root: PathBuf,
    }
    impl Tree {
        fn new(name: &str) -> Self {
            let root = fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("s17p3-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            for dir in ["home/Library/Application Support/app/acct/projects", "home/.ssh", "home/proj/sub", "home/proj/.git", "home/proj2", "other"] {
                fs::create_dir_all(root.join(dir)).unwrap();
            }
            for file in ["home/.ssh/key", "home/secret.txt", "home/.claude.json", "home/proj/a.txt", "home/proj/sub/f.txt", "home/proj/.git/config", "home/proj2/x", "other/o.txt"] {
                fs::write(root.join(file), "x").unwrap();
            }
            let proj = root.join("home/proj");
            symlink("sub", proj.join("link_in")).unwrap();
            symlink(root.join("other"), proj.join("link_out")).unwrap();
            symlink("../../other/o.txt", proj.join("sub/up_out")).unwrap();
            symlink(root.join("other/o.txt"), proj.join("file_link")).unwrap();
            symlink("nowhere", proj.join("dangling")).unwrap();
            symlink("../.ssh", proj.join("link_ssh")).unwrap();
            Self { root }
        }
        fn p(&self, rel: &str) -> PathBuf {
            self.root.join(rel)
        }
        fn folder(&self) -> PathBuf {
            self.p("home/proj")
        }
        fn deny(&self) -> Vec<PathBuf> {
            deny_list(&self.p("home"), &self.p("home/Library/Application Support/app"), &self.p("home/Library/Application Support/app/acct")).unwrap()
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// The nearest existing parent of `path`, as a real path: the invariant behind "inside"
    fn nearest_real(path: &Path) -> PathBuf {
        path.ancestors().find_map(|a| fs::canonicalize(a).ok()).unwrap()
    }

    #[test]
    fn tool_paths_table() {
        let t = Tree::new("table");
        let (f, proj) = (t.folder(), t.p("home/proj").display().to_string());
        let upper = proj.to_uppercase();
        let case_insensitive = fs::metadata(t.p("HOME/PROJ/A.TXT")).is_ok();
        let firm = format!("/System/Volumes/Data{proj}/a.txt");
        // (path as the tool gives it, the real path when inside, `None` when not)
        let inside = |rel: &str| Some(t.p(&format!("home/proj/{rel}")));
        let cases: Vec<(String, Option<PathBuf>)> = vec![
            ("a.txt".into(), inside("a.txt")),
            ("./a.txt".into(), inside("a.txt")),
            ("sub/f.txt".into(), inside("sub/f.txt")),
            ("sub/../a.txt".into(), inside("a.txt")),
            (format!("{proj}/a.txt"), inside("a.txt")),
            (format!("{proj}//sub/./f.txt"), inside("sub/f.txt")),
            ("new.txt".into(), inside("new.txt")),
            ("sub/new/deep/x.txt".into(), inside("sub/new/deep/x.txt")),
            (".".into(), Some(f.clone())),
            (proj.clone(), Some(f.clone())),
            ("sub/".into(), inside("sub")),
            ("link_in/f.txt".into(), inside("sub/f.txt")), // a link that stays inside: the real path is given
            (".git/config".into(), inside(".git/config")),  // inside for Rust; the profile bans `.git`
            ("../proj/a.txt".into(), inside("a.txt")),
            ("../other/o.txt".into(), None),
            ("sub/../../other/o.txt".into(), None),
            (t.p("other/o.txt").display().to_string(), None),
            ("/etc/hosts".into(), None),
            ("/".into(), None),
            ("..".into(), None),
            ("link_out/o.txt".into(), None),
            ("link_out".into(), None),
            ("file_link".into(), None),
            ("sub/up_out".into(), None),
            ("dangling".into(), None),
            ("dangling/x".into(), None),
            ("link_ssh/key".into(), None),
            ("../.ssh/key".into(), None),
            ("../proj2/x".into(), None), // shares the text prefix `proj`, not the folder
            (format!("{proj}2/x"), None),
            ("~/a.txt".into(), None),
            ("~".into(), None),
            ("".into(), None),
            ("a\0b".into(), None),
            ("new/../../x".into(), None),  // `..` after a part that is not there
            ("a.txt/..".into(), None),     // `..` of a file
            ("a.txt/x".into(), None),      // a file is no folder
            ("sub/../..".into(), None),
            (firm, None), // the firmlink spelling is never taken for inside (fail closed)
        ];
        assert!(cases.len() >= 25);
        for (raw, want) in &cases {
            let got = tool_path_inside(&f, raw);
            assert_eq!(&got, want, "tool path {raw:?}");
            if let Some(real) = got {
                assert!(under_folded(&nearest_real(&real), &f), "inside, but its real path is outside: {raw:?}");
            }
        }
        if case_insensitive {
            // the folder's name in capitals, a file in capitals, and the long s
            assert!(tool_path_inside(&f, &format!("{upper}/A.TXT")).is_some());
            assert!(tool_path_inside(&f, "SUB/F.TXT").is_some());
            assert!(tool_path_inside(&f, "Link_In/f.txt").is_some());
            assert!(tool_path_inside(&f, "link_ſsh/key").is_none());
        }
    }

    #[test]
    fn a_changed_tree_is_judged_again() {
        let t = Tree::new("again");
        let f = t.folder();
        assert!(tool_path_inside(&f, "swap/x").is_some()); // not there yet
        symlink(t.p("other"), f.join("swap")).unwrap();
        assert!(tool_path_inside(&f, "swap/x").is_none()); // now a link out
        // the folder given in a form that is not canonical never gives "inside"
        let alias = t.p("alias");
        symlink(&f, &alias).unwrap();
        assert!(tool_path_inside(&alias, "a.txt").is_none());
        assert!(tool_path_inside(Path::new("proj"), "a.txt").is_none());
    }

    #[test]
    fn denied_paths_table() {
        let t = Tree::new("deny");
        let (f, deny) = (t.folder(), t.deny());
        let (home, acct) = (t.p("home").display().to_string(), t.p("home/Library/Application Support/app/acct").display().to_string());
        let data = t.p("home/Library/Application Support/app").display().to_string();
        let denied = |raw: &str| denied_at_once(&f, &deny, raw);
        for raw in [
            format!("{home}/.ssh/key"),
            format!("{home}/.ssh"),
            format!("{home}/.SSH/key"),
            format!("{home}/.ſsh/key"),
            format!("{home}/.claude.json"),
            format!("{home}/.claude/settings.json"), // not there: judged by its parent
            format!("{home}/.config/x"),
            format!("{home}/Library"),
            format!("{home}/Library/Preferences/x.plist"),
            acct.clone(),
            format!("{acct}/.credentials.json"),
            format!("{acct}/settings.json"),
            format!("{acct}/projects/s.jsonl"),
            data.clone(),
            format!("{data}/anything"),
            "link_ssh/key".to_string(), // a link in the folder to .ssh
            "../.ssh/key".to_string(),
            "sub/../../.ssh/key".to_string(),
        ] {
            assert!(denied(&raw), "should be denied: {raw}");
        }
        for raw in [
            "a.txt",
            "sub/f.txt",
            "new.txt",
            "../other/o.txt", // outside, but not on the list: declined as outside, not here
            "../secret.txt",
            &format!("{home}/secret.txt"),
            &format!("{home}/Libraryx"),
            &format!("{home}/.sshx/key"),
            "~/.ssh/key", // never expanded; `tool_path_inside` is None for it
            "",
        ] {
            assert!(!denied(raw), "should not be on the list: {raw}");
        }
        assert!(tool_path_inside(&f, "~/.ssh/key").is_none());
    }

    #[test]
    fn deny_list_names_the_protected_places() {
        let t = Tree::new("list");
        let list = t.deny();
        let has = |rel: &str| list.contains(&t.p(rel));
        assert!(has("home/.ssh") && has("home/.claude.json") && has("home/Library"));
        assert!(has("home/Library/Application Support/app") && has("home/Library/Application Support/app/acct"));
        assert!(deny_list(&t.p("nope"), &t.p("home"), &t.p("home")).is_err());
    }
}

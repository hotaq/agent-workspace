//! S17 PR 3: where a Claude tool path points, judged in Rust (Approach 6). Advisory: it says when to show a card or
//! decline. It has the usual time-of-check gap; the wall is the Seatbelt profile (`folder_profile`).

use crate::workspace::{under_folded, HOME_DENY};
use std::io;
use std::path::{Component, Path, PathBuf};

use super::invalid;

pub(super) fn resolved(path: &Path) -> io::Result<PathBuf> {
    fn walk(path: &Path, depth: usize) -> io::Result<PathBuf> {
        if depth > 40 {
            return Err(invalid("too many sandbox path links"));
        }
        match std::fs::canonicalize(path) {
            Ok(path) => Ok(path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let parent = path.parent().ok_or_else(|| invalid("path has no parent"))?;
                let name = path
                    .file_name()
                    .ok_or_else(|| invalid("path has no name"))?;
                if let Ok(target) = std::fs::read_link(path) {
                    let target = if target.is_absolute() {
                        target
                    } else {
                        parent.join(target)
                    };
                    return walk(&target, depth + 1);
                }
                Ok(walk(parent, depth + 1)?.join(name))
            }
            Err(e) => Err(e),
        }
    }
    walk(path, 0)
}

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

/// True when the volume of `path` is case-sensitive, or cannot be asked (fail closed). The app's runtime is macOS-only;
/// elsewhere (the Linux CI runs the tests of this file) there is nothing to ask.
#[cfg(target_os = "macos")]
fn volume_case_sensitive(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return true };
    // SAFETY: `path` is a NUL-terminated string that lives through the call.
    unsafe { libc::pathconf(path.as_ptr(), libc::_PC_CASE_SENSITIVE) != 0 }
}
#[cfg(not(target_os = "macos"))]
fn volume_case_sensitive(_: &Path) -> bool {
    false
}

/// True when `path` or any folder above it (each asked with `ask`) is case-sensitive. There `proj` and `PROJ` are two
/// folders, but Seatbelt matches a whole path without case, so a folder chat is refused (Engineering Lead, after
/// Tester's find on #154). The volume of a folder says nothing of its parents: a case twin can differ above a mount
/// point (`/Volumes/backup` and `/Volumes/Backup`), so every ancestor is asked.
pub(super) fn case_sensitive_with(path: &Path, ask: impl Fn(&Path) -> bool) -> bool {
    path.ancestors().any(ask)
}

pub(crate) fn case_sensitive(path: &Path) -> bool {
    case_sensitive_with(path, volume_case_sensitive)
}

/// True when a name, as the tool wrote it, is a protected one: on the shared write-protected list, a name the card never
/// grants, or an `.envrc` of any suffix. The names of links passed through count, so `AGENTS.md -> docs/ai.md` is judged
/// by the name the owner's other tools know it by (Security M1 of #236)
fn written_protected(raw: &str) -> bool {
    use crate::workspace::{banned_name, fold, write_protected};
    let path = Path::new(raw);
    write_protected(path)
        || path.components().any(|c| {
            let name = c.as_os_str().to_string_lossy();
            banned_name(&name) || fold(&name).starts_with(".envrc")
        })
}

/// What [`protected_link_targets`] found
#[derive(Debug, Default)]
pub(crate) struct LinkTargets {
    /// Every target: never written with no card, never written by a command
    pub(crate) write: Vec<PathBuf>,
    /// The targets of links with a banned name or `.envrc*` (`.env -> secrets.txt`): not read either
    pub(crate) secret: Vec<PathBuf>,
}

/// The real places that the protected names at the FOLDER ROOT point to when they are links to a place inside the folder
/// (a file or a whole tree): `AGENTS.md -> docs/ai.md`, `.husky -> tools/hooks`. Seatbelt and the judge both see the
/// resolved path, so the name alone does not cover the target. One listing of the root and one `lstat` per protected
/// name, no walk of the tree. A link that leads outside the folder is already refused. Any error is returned: the caller
/// fails safe (the judge asks for every write; a command is not run). Links deeper in the tree and links made after the
/// listing are a documented residual (S21 story).
pub(crate) fn protected_link_targets(folder: &Path) -> io::Result<LinkTargets> {
    use crate::workspace::{banned_name, fold, PROTECTED_NAMES, PROTECTED_TREES};
    let mut targets = LinkTargets::default();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let folded = fold(&name);
        let protected = PROTECTED_NAMES.contains(&folded.as_str())
            || PROTECTED_TREES.contains(&folded.as_str())
            || folded.starts_with(".envrc")
            || banned_name(&name);
        if !protected || !std::fs::symlink_metadata(entry.path())?.file_type().is_symlink() {
            continue;
        }
        let target = resolved(&entry.path())?;
        if target.starts_with(folder) {
            // a banned name or `.envrc*` is unreadable too (the profiles refuse it read and write); the write-protected
            // names (`AGENTS.md`, `.husky`, ...) stay readable (Security I2 of #236)
            if banned_name(&name) || folded.starts_with(".envrc") {
                targets.secret.push(target.clone());
            }
            targets.write.push(target);
        }
    }
    Ok(targets)
}

/// The real path of `raw` when it is `folder` or lies under it, else `None`. The compare is exact: `realpath` gives every
/// existing part in the case it has on disk, so no folding is needed, and none is done, because on a case-sensitive
/// volume `PROJ` is not `proj` (Tester, #154). `folder` must come from `check_folder` (canonical); any other form can
/// only make the answer `None`. Always `None` when the folder or a parent is on a case-sensitive volume.
pub(super) fn tool_path_inside(folder: &Path, raw: &str) -> Option<PathBuf> {
    if case_sensitive(folder) {
        return None;
    }
    resolve(folder, raw).filter(|real| real.starts_with(folder))
}

/// What a tool never reaches, whatever the card says: the account dir, the data dir, `.claude.json` and every
/// `HOME_DENY` path, as written and as resolved
pub(crate) fn deny_list(home: &Path, data: &Path, account: &Path) -> io::Result<Vec<PathBuf>> {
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

/// What the app decides when a folder chat's tool asks to use a path
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Refused at once, with no card; the text says which rule it met first
    Deny(&'static str),
    /// Waits for the owner's card: the real path of the one file to write (a file that other agents or tools read or run
    /// on their own, or one that has more than one name)
    Ask(PathBuf),
    /// An ordinary file of the folder: written with no card (S21 PR 6: like Codex), the real path of the one file. Only
    /// from a judge built with `free_edits` (every real chat since the S21 flip; a test sets it); any other asks.
    Allow(PathBuf),
}

/// The file tools of a folder chat; only `Edit` and `Write` (S17 PR 5) can ask, and only for a file in the folder
pub(crate) struct Judge {
    folder: PathBuf,
    deny: Vec<PathBuf>,
    /// False: every write inside the folder opens a card (today's behaviour). True: an ordinary file is written with no
    /// card. Follows the same default as the commands (`COMMANDS_BY_DEFAULT`, S21); both are on in every real chat.
    free_edits: bool,
    /// The places that a protected name of the folder root is a link to (see [`protected_link_targets`]); written only after a card
    link_targets: Vec<PathBuf>,
    /// The targets of links with a banned name (`.env -> secrets.txt`): refused for every tool, as the name itself is
    secret_targets: Vec<PathBuf>,
    /// The root could not be read: nothing is known about its links, so every write asks
    links_unknown: bool,
}

impl Judge {
    /// `folder` is the real path `check_folder` gave; `deny` is [`deny_list`]; `free_edits` is the S21 default (see the field)
    pub(crate) fn new(folder: PathBuf, deny: Vec<PathBuf>, free_edits: bool) -> Self {
        let (found, links_unknown) = match protected_link_targets(&folder) {
            Ok(found) => (found, false),
            Err(_) => (LinkTargets::default(), true),
        };
        Self { folder, deny, free_edits, link_targets: found.write, secret_targets: found.secret, links_unknown }
    }

    /// True when `real` (inside the folder) is a place the profile never lets a tool write: `.claude/**` and `.mcp.json`
    /// (compared as macOS does: no case, `ſ` is `s`)
    fn own_protected(&self, real: &Path) -> bool {
        let Ok(rest) = real.strip_prefix(&self.folder) else { return false };
        let names: Vec<_> = rest.components().map(|c| crate::workspace::fold(&c.as_os_str().to_string_lossy())).collect();
        names.iter().any(|n| n == ".claude") || names.last().is_some_and(|n| n == ".mcp.json")
    }

    /// True when `real` (inside the folder) is a file that is never written with no card: on the shared write-protected
    /// list (judged on the whole real path, like `command_profile` does, so a folder that itself sits in a `.github`,
    /// `.vscode` or `.husky` asks for every write), a name the card never grants (`.git`, `.codex`, `.agents`, `.aws`, `.env`
    /// files: the card layer then declines it, as it did before S21 PR 6, so these never reach `Allow`), or an existing
    /// file with more than one name (a hard link could be one of those files under another name)
    fn asks_every_time(&self, real: &Path) -> bool {
        crate::workspace::write_protected(real)
            || real.components().any(|c| crate::workspace::banned_name(&c.as_os_str().to_string_lossy()))
            // `.envrc` with any suffix (`.envrc.local`): direnv-style files that a shell runs on its own; the profiles refuse the same names
            || real.components().any(|c| crate::workspace::fold(&c.as_os_str().to_string_lossy()).starts_with(".envrc"))
            || std::fs::symlink_metadata(real).is_ok_and(|m| std::os::unix::fs::MetadataExt::nlink(&m) > 1)
            // the target of a protected name that is a link (`AGENTS.md -> docs/ai.md`): the same file under its other name
            || self.links_unknown
            || self.link_targets.iter().any(|target| under_folded(real, target))
    }

    /// `raw` leads to a place that a link with a banned name points to
    fn leads_to_secret(&self, raw: &str) -> bool {
        !self.secret_targets.is_empty() && resolve(&self.folder, raw).is_some_and(|real| self.secret_targets.iter().any(|t| under_folded(&real, t)))
    }

    /// The chat's real folder
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// The real working folder of a command (S21): `cwd` (relative to the folder, or absolute) or the folder itself.
    /// `None` when it is not a real folder inside the chat's folder, or is a protected place: the command is then
    /// refused. Judged on disk each time it is asked, so a link changed since the allow is seen.
    pub(crate) fn command_cwd(&self, cwd: Option<&str>) -> Option<PathBuf> {
        let raw = cwd.unwrap_or(".");
        if denied_at_once(&self.folder, &self.deny, raw) {
            return None;
        }
        tool_path_inside(&self.folder, raw).filter(|real| real.is_dir())
    }

    /// What to do with a request of `tool` with `input`. Protected places first (no card ever), then a path outside the
    /// folder, then anything else that asks: a read inside the folder is refused (the CLI does not ask for one; an ask
    /// that comes anyway is not understood), a write of an ordinary file inside the folder is allowed with no card when the
    /// judge has `free_edits`, and every other write opens a card.
    pub(crate) fn verdict(&self, tool: &str, input: &serde_json::Value) -> Verdict {
        const PROTECTED: &str = "This place is protected and cannot be used.";
        const OUTSIDE: &str = "This path is outside the folder.";
        if input.get("host").is_some() {
            return Verdict::Deny("Network access is not allowed in a folder chat.");
        }
        if !["Read", "Edit", "Write", "Glob", "Grep"].contains(&tool) {
            return Verdict::Deny("This tool is not allowed in a folder chat.");
        }
        let writes = ["Edit", "Write"].contains(&tool);
        let mut raws: Vec<&str> = Vec::new();
        // a write tool is judged by its `file_path` alone, which it must have; the others by every path they name
        for key in if writes { &["file_path"][..] } else { &["file_path", "path"][..] } {
            if let Some(path) = input.get(key).and_then(|v| v.as_str()) {
                raws.push(path);
            }
        }
        if writes && raws.is_empty() {
            return Verdict::Deny("This request has no file path.");
        }
        // a pattern that names a place (an absolute glob, or one that climbs out) is judged by its literal folder
        if let Some(pattern) = input.get("pattern").and_then(|v| v.as_str()).filter(|_| tool == "Glob") {
            if pattern.starts_with(['/', '~']) || pattern.contains("..") {
                let end = pattern.find(['*', '?', '[', '{']).unwrap_or(pattern.len());
                raws.push(pattern[..end].rsplit_once('/').map_or(&pattern[..end], |(dir, _)| if dir.is_empty() { "/" } else { dir }));
            }
        }
        if raws.iter().any(|raw| denied_at_once(&self.folder, &self.deny, raw) || self.leads_to_secret(raw)) {
            return Verdict::Deny(PROTECTED);
        }
        let reals: Vec<Option<PathBuf>> = raws.iter().map(|raw| tool_path_inside(&self.folder, raw)).collect();
        if reals.iter().any(Option::is_none) {
            return Verdict::Deny(OUTSIDE);
        }
        // a path written with a protected name asks, even when a link leads it to an ordinary file (Security M1 of #236)
        let by_protected_name = raws.first().is_some_and(|raw| written_protected(raw));
        match (writes, reals.into_iter().next().flatten()) {
            (true, Some(real)) if self.own_protected(&real) => Verdict::Deny(PROTECTED),
            (true, Some(real)) if real.is_dir() => Verdict::Deny("This is a folder, not a file."),
            (true, Some(real)) if !self.free_edits || by_protected_name || self.asks_every_time(&real) => Verdict::Ask(real),
            (true, Some(real)) => Verdict::Allow(real),
            _ => Verdict::Deny("This needs an approval, which is not available."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::sandbox;
    use std::fs;
    use std::os::unix::fs::symlink;

    struct Tree {
        root: PathBuf,
    }
    impl Tree {
        fn new(name: &str) -> Self {
            let root = fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("s17p3-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            for dir in ["home/Library/Application Support/app/acct/projects", "home/Library/Application Support/app/acct/tmp", "home/.ssh", "home/proj/sub", "home/proj/.git", "home/proj2", "other"] {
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
                assert!(nearest_real(&real).starts_with(&f), "inside, but its real path is outside: {raw:?}");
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

    /// A real case-sensitive volume (a 20 MB disk image; skipped, with the reason, where `hdiutil` cannot make one)
    #[cfg(target_os = "macos")]
    #[test]
    fn a_case_sensitive_volume_is_refused_and_the_home_volume_is_not() {
        use std::process::Command;
        let t = Tree::new("case");
        assert!(!case_sensitive(&t.root), "the volume of the temp folder is the usual one");
        assert!(!case_sensitive(&t.folder()));
        assert!(case_sensitive(&t.p("not/there")), "a volume that cannot be asked is refused");
        assert!(tool_path_inside(&t.folder(), "a.txt").is_some());

        let (image, mount) = (t.p("cs.sparseimage"), t.p("cs"));
        fs::create_dir(&mount).unwrap();
        let hdiutil = |args: &[&str]| Command::new("/usr/bin/hdiutil").args(args).output().is_ok_and(|o| o.status.success());
        if !hdiutil(&["create", "-quiet", "-size", "20m", "-fs", "Case-sensitive APFS", "-type", "SPARSE", image.to_str().unwrap()])
            || !hdiutil(&["attach", "-quiet", "-nobrowse", "-mountpoint", mount.to_str().unwrap(), image.to_str().unwrap()])
        {
            eprintln!("skipped: hdiutil could not make or attach a case-sensitive volume here");
            return;
        }
        struct Detach(PathBuf);
        impl Drop for Detach {
            fn drop(&mut self) {
                let _ = Command::new("/usr/bin/hdiutil").args(["detach", "-force", "-quiet"]).arg(&self.0).output();
            }
        }
        let _detach = Detach(mount.clone());
        let mount = fs::canonicalize(&mount).unwrap();
        let (proj, upper) = (mount.join("proj"), mount.join("PROJ"));
        fs::create_dir(&proj).unwrap();
        fs::create_dir(&upper).unwrap(); // two folders: this is why it is refused
        fs::write(upper.join("secret"), "x").unwrap();
        fs::write(proj.join("a.txt"), "x").unwrap();
        assert!(case_sensitive(&proj));
        for raw in ["a.txt", "../PROJ/secret", "../PROJ/new", "new.txt"] {
            assert!(tool_path_inside(&proj, raw).is_none(), "{raw}");
        }
        let built = sandbox::folder_profile(
            &t.p("home"),
            &t.p("home/Library/Application Support/app"),
            &t.p("home/Library/Application Support/app/acct"),
            Path::new("/usr/bin/perl"),
            &t.p("home/Library/Application Support/app/acct/tmp"),
            None,
            &proj,
        );
        assert!(built.is_err_and(|e| e.to_string().contains("folder is on a case-sensitive")));
        // the account dir on the volume, the folder on the usual one
        let (data, acct, tmp) = (mount.join("data"), mount.join("data/acct"), mount.join("data/acct/tmp"));
        fs::create_dir_all(&tmp).unwrap();
        let built = sandbox::folder_profile(
            &t.p("home"),
            &data,
            &acct,
            Path::new("/usr/bin/perl"),
            &tmp,
            None,
            &t.folder(),
        );
        assert!(built.is_err_and(|e| e.to_string().contains("account dir is on a case-sensitive")));
        // the pinned binary on the volume, the folder and the account dir on the usual one
        let on_volume = mount.join("claude");
        fs::copy("/usr/bin/perl", &on_volume).unwrap();
        let built = sandbox::folder_profile(
            &t.p("home"),
            &t.p("home/Library/Application Support/app"),
            &t.p("home/Library/Application Support/app/acct"),
            &on_volume,
            &t.p("home/Library/Application Support/app/acct/tmp"),
            None,
            &t.folder(),
        );
        assert!(built.is_err_and(|e| e.to_string().contains("binary is on a case-sensitive")));
    }

    #[test]
    fn a_case_sensitive_ancestor_counts_and_an_error_counts() {
        let on = |mount: &'static str| move |p: &Path| p == Path::new(mount);
        let path = Path::new("/Volumes/backup/work/proj");
        assert!(case_sensitive_with(path, on("/Volumes/backup"))); // a mount above the folder
        assert!(case_sensitive_with(path, on("/Volumes/backup/work/proj"))); // the folder's own volume
        assert!(case_sensitive_with(path, on("/")));
        assert!(!case_sensitive_with(path, on("/Volumes/other")));
        assert!(!case_sensitive_with(path, |_| false));
        // an unreadable answer is "true" in the real asker, and one such ancestor is enough
        assert!(case_sensitive_with(path, |p| p == Path::new("/Volumes")));
        #[cfg(target_os = "macos")]
        assert!(case_sensitive(Path::new("/no/such/place")));
    }

    #[test]
    fn the_profile_asks_about_the_folder_the_account_dir_the_binary_and_all_their_parents() {
        let on = |mount: &'static str| move |p: &Path| p == Path::new(mount);
        let (folder, account) = (Path::new("/Volumes/backup/work/proj"), Path::new("/Users/me/Library/app/acct"));
        let binary = Path::new("/Users/me/Library/app/runtime/abc/claude");
        let check = |ask: &dyn Fn(&Path) -> bool| sandbox::refuse_case_sensitive(folder, account, binary, ask).map_err(|e| e.to_string());
        assert!(check(&|_| false).is_ok());
        assert!(check(&on("/Volumes/other")).is_ok());
        assert!(check(&on("/Volumes/backup")).unwrap_err().contains("folder")); // a mount above the folder
        assert!(check(&on("/Volumes/backup/work/proj")).unwrap_err().contains("folder"));
        assert!(check(&on("/Users/me/Library")).unwrap_err().contains("account dir")); // above the account dir
        assert!(check(&on("/Users/me/Library/app/acct")).unwrap_err().contains("account dir"));
        assert!(check(&on("/")).unwrap_err().contains("folder"));
        // the pinned binary: its own volume or a mount above it (Tester, #154; Engineering Lead's call)
        assert!(check(&on("/Users/me/Library/app/runtime")).unwrap_err().contains("binary"));
        assert!(check(&on("/Users/me/Library/app/runtime/abc/claude")).unwrap_err().contains("binary"));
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

    /// S27 G1: the MCP secret files (`<data>/mcp-secrets`) are in the data folder, so no file tool reaches them, even from a chat whose
    /// own folder is the home, with the path as written, as a pattern, or through a link inside the folder
    #[test]
    fn the_mcp_secret_store_is_out_of_reach_of_every_file_tool() {
        let t = Tree::new("mcp-secrets");
        let secrets = t.p("home/Library/Application Support/app/mcp-secrets");
        fs::create_dir_all(&secrets).unwrap();
        fs::write(secrets.join("s.json"), "{}").unwrap();
        symlink(secrets.join("s.json"), t.p("home/proj/link.json")).unwrap();
        let judge = Judge::new(fs::canonicalize(t.p("home")).unwrap(), t.deny(), true);
        let denied = Verdict::Deny("This place is protected and cannot be used.");
        let file = secrets.join("s.json").to_string_lossy().into_owned();
        for tool in ["Read", "Edit", "Write"] {
            assert_eq!(judge.verdict(tool, &serde_json::json!({"file_path": file})), denied, "{tool}");
            assert_eq!(judge.verdict(tool, &serde_json::json!({"file_path": t.p("home/proj/link.json")})), denied, "{tool} by a link");
        }
        assert_eq!(judge.verdict("Read", &serde_json::json!({"file_path": secrets})), denied);
        assert_eq!(judge.verdict("Grep", &serde_json::json!({"pattern": "x", "path": secrets})), denied);
        assert_eq!(judge.verdict("Glob", &serde_json::json!({"pattern": format!("{}/*", secrets.display())})), denied);
        assert_eq!(judge.verdict("Glob", &serde_json::json!({"pattern": "*.json", "path": secrets})), denied);
    }

    #[test]
    fn the_judge_says_protected_first_then_outside_and_a_write_inside_is_allowed_unless_the_file_is_asked_every_time() {
        const PROTECTED: Verdict = Verdict::Deny("This place is protected and cannot be used.");
        const OUTSIDE: Verdict = Verdict::Deny("This path is outside the folder.");
        const WAIT: Verdict = Verdict::Deny("This needs an approval, which is not available.");
        let t = Tree::new("judge");
        let judge = Judge::new(t.folder(), t.deny(), true);
        let at = |rel: &str| t.p(rel).to_string_lossy().into_owned();
        let read = |path: &str| judge.verdict("Read", &serde_json::json!({ "file_path": path }));
        let write = |tool: &str, path: &str| judge.verdict(tool, &serde_json::json!({ "file_path": path }));
        // the account, the data and the home's protected places: at once, also when they are outside the folder
        assert_eq!(read(&at("home/.ssh/key")), PROTECTED);
        assert_eq!(read(&at("home/Library/Application Support/app/acct/tmp")), PROTECTED);
        assert_eq!(read(&at("home/.claude.json")), PROTECTED);
        assert_eq!(judge.verdict("Grep", &serde_json::json!({"pattern": "x", "path": at("home/.ssh")})), PROTECTED);
        assert_eq!(judge.verdict("Glob", &serde_json::json!({"pattern": format!("{}/*", at("home/.ssh"))})), PROTECTED);
        for tool in ["Edit", "Write"] {
            for path in [at("home/.ssh/key"), at("home/Library/Application Support/app/acct/new"), at("home/.claude.json")] {
                assert_eq!(write(tool, &path), PROTECTED, "{tool} {path}");
            }
        }
        // a place that is not protected and not in the folder: outside
        for outside in [at("home/secret.txt"), at("other/o.txt"), at("home/proj2/x"), "/etc/hosts".into(), "~/x".into(), "~".into(), "../other/o.txt".into(), at("home/proj/../secret.txt"), at("home/proj/link_out/o.txt"), at("home/proj/file_link")] {
            assert_eq!(read(&outside), OUTSIDE, "{outside}");
            assert_eq!(write("Write", &outside), OUTSIDE, "{outside}");
            assert_eq!(write("Edit", &outside), OUTSIDE, "{outside}");
        }
        assert_eq!(judge.verdict("Glob", &serde_json::json!({"pattern": "../*"})), OUTSIDE);
        assert_eq!(judge.verdict("Glob", &serde_json::json!({"pattern": "~/*"})), OUTSIDE);
        // a read inside the folder never opens a card
        for inside in [at("home/proj/a.txt"), at("home/proj/sub/f.txt"), "a.txt".into()] {
            assert_eq!(read(&inside), WAIT, "{inside}");
        }
        assert_eq!(judge.verdict("Grep", &serde_json::json!({"pattern": "x"})), WAIT);
        assert_eq!(judge.verdict("Glob", &serde_json::json!({"pattern": "**/*.rs"})), WAIT);
        // a write of an ordinary file inside the folder is allowed with no card, with the real path (a new file too, a
        // relative one, one through a link that stays inside)
        for tool in ["Edit", "Write"] {
            assert_eq!(write(tool, &at("home/proj/a.txt")), Verdict::Allow(t.p("home/proj/a.txt")), "{tool}");
            assert_eq!(write(tool, &at("home/proj/sub/new.txt")), Verdict::Allow(t.p("home/proj/sub/new.txt")), "{tool}");
            assert_eq!(write(tool, "sub/../a.txt"), Verdict::Allow(t.p("home/proj/a.txt")), "{tool}");
            assert_eq!(write(tool, "link_in/f.txt"), Verdict::Allow(t.p("home/proj/sub/f.txt")), "{tool}");
            // a name that only looks like one asked every time, or lies above/beside it, is ordinary
            for name in ["AGENTS.md.bak", "docs/AGENTS.md.txt", "MYCLAUDE.md", ".githubx/a", "github/a.yml", ".husky2/a", "a/.vscodes/b"] {
                assert_eq!(write(tool, name), Verdict::Allow(t.p("home/proj").join(name)), "{tool} {name}");
            }
        }
        // the files other agents or tools read or run on their own keep the card, at any depth, in any case, with `ſ`, and
        // the WHOLE of `.vscode/`, `.github/` and `.husky/` (not only the workflows and tasks.json)
        for tool in ["Edit", "Write"] {
            for name in [
                "AGENTS.md", "sub/agents.MD", "CLAUDE.md", "CLAUDE.local.md", "AGENTſ.md", "agentſ.override.md", "Agents.Override.md", ".envrc", "sub/.ENVRC",
                ".github/workflows/ci.yml", ".github/actions/x/action.yml", ".github/dependabot.yml", ".GitHub/new.yml",
                ".vscode/tasks.json", ".vscode/launch.json", ".VSCODE/x", ".vſcode/settings.json", ".husky/pre-commit", "sub/.husky/x",
            ] {
                assert_eq!(write(tool, name), Verdict::Ask(t.p("home/proj").join(name)), "{tool} {name}");
            }
        }
        // a file reached through a link is judged by where it really is
        symlink("AGENTS.md", t.folder().join("notes.txt")).unwrap();
        fs::write(t.folder().join("AGENTS.md"), "x").unwrap();
        assert_eq!(write("Write", "notes.txt"), Verdict::Ask(t.p("home/proj/AGENTS.md")));
        // an existing file with a second name (a hard link) is asked about, as it could be one of those files
        fs::hard_link(t.folder().join("AGENTS.md"), t.folder().join("copy.txt")).unwrap();
        assert_eq!(write("Write", "copy.txt"), Verdict::Ask(t.p("home/proj/copy.txt")));
        // a folder is not a file to write
        for dir in [".", "sub", "sub/"] {
            assert_eq!(write("Write", dir), Verdict::Deny("This is a folder, not a file."), "{dir}");
        }
        // the places of its own that the profile never lets a tool write
        for protected in [".claude/settings.json", ".Claude/x", "sub/.CLAUDE/hooks/h", ".mcp.json", "sub/.MCP.JSON", ".mcp.jſon", "sub/.MCP.JſON"] {
            assert_eq!(write("Write", protected), PROTECTED, "{protected}");
        }
        // a write tool is judged by its `file_path` alone, and must have one
        assert_eq!(judge.verdict("Write", &serde_json::json!({ "content": "x" })), Verdict::Deny("This request has no file path."));
        assert_eq!(judge.verdict("Edit", &serde_json::json!({ "file_path": 7 })), Verdict::Deny("This request has no file path."));
        // a network ask is refused, whatever tool carries it
        for tool in ["Read", "Write", "SandboxNetworkAccess"] {
            assert_eq!(judge.verdict(tool, &serde_json::json!({ "host": "example.com" })), Verdict::Deny("Network access is not allowed in a folder chat."), "{tool}");
        }
        // any other tool, whatever it names
        for tool in ["Bash", "WebFetch", "Task", "read", "write", ""] {
            assert_eq!(judge.verdict(tool, &serde_json::json!({ "file_path": at("home/proj/a.txt") })), Verdict::Deny("This tool is not allowed in a folder chat."), "{tool}");
        }
        // a request that names a path outside is refused whole
        assert_eq!(judge.verdict("Read", &serde_json::json!({ "file_path": at("home/proj/a.txt"), "path": at("other") })), OUTSIDE);
    }

    /// S21 PR 6: a judge without `free_edits` (only a test builds one now) opens a card for every write
    /// inside the folder, an ordinary file too; the rest of its verdicts do not change.
    #[test]
    fn a_judge_without_free_edits_asks_for_every_write_inside_the_folder() {
        let t = Tree::new("judge-gate");
        let (off, on) = (Judge::new(t.folder(), t.deny(), false), Judge::new(t.folder(), t.deny(), true));
        for tool in ["Edit", "Write"] {
            for name in ["a.txt", "sub/new.txt", "AGENTS.md", ".github/ci.yml"] {
                let input = serde_json::json!({ "file_path": name });
                assert_eq!(off.verdict(tool, &input), Verdict::Ask(t.p("home/proj").join(name)), "{tool} {name}");
            }
            let plain = serde_json::json!({ "file_path": "a.txt" });
            assert_eq!(on.verdict(tool, &plain), Verdict::Allow(t.p("home/proj/a.txt")), "{tool}");
        }
        // the refusals are the same with the gate off
        for (tool, input) in [
            ("Write", serde_json::json!({ "file_path": ".mcp.json" })),
            ("Write", serde_json::json!({ "file_path": "sub" })),
            ("Write", serde_json::json!({ "file_path": t.p("other/o.txt") })),
            ("Write", serde_json::json!({ "file_path": t.p("home/.ssh/key") })),
            ("Bash", serde_json::json!({ "file_path": "a.txt" })),
        ] {
            assert_eq!(off.verdict(tool, &input), on.verdict(tool, &input), "{tool} {input}");
        }
    }

    /// Tester F1 of #233: a name the card never grants (`.git`, `.codex`, `.agents`, `.aws`, `.env` files) never reaches
    /// `Allow`, at any depth and in any case: it keeps the answer it had before (a card, which the filter declines).
    #[test]
    fn the_names_the_card_never_grants_are_never_written_with_no_card() {
        let t = Tree::new("judge-banned");
        let on = Judge::new(t.folder(), t.deny(), true);
        for name in [
            ".git/config", ".git/hooks/pre-commit", ".GIT/hooks/post-merge", "sub/.git/config", ".codex/config.toml", ".CODEX/hooks.json",
            ".agents/skills/x.md", "sub/.Agents/a", ".aws/credentials", ".AWS/config", ".env", "sub/.ENV", ".env.local", ".env.production", "app.env", "sub/prod.env",
            ".envrc", ".envrc.local", "sub/.ENVRC.private", ".envrc2",
            // a directory named like it (Tester's survivor on #234): every file under it keeps the card too
            ".envrc.d/x.sh", "sub/.envrc/deep/file.txt", ".ENVRC.d/a/b/c",
        ] {
            for tool in ["Edit", "Write"] {
                // (the path inside the answer is the real one: on a case-blind disk its case is the one on disk)
                let v = on.verdict(tool, &serde_json::json!({ "file_path": name }));
                assert!(matches!(&v, Verdict::Ask(p) if p.starts_with(t.p("home/proj"))), "{tool} {name}: {v:?}");
            }
        }
        // look-alikes are ordinary
        for name in [".gitignore", ".github-notes.txt", "envfile.txt", "envrc.txt", "sub/my.envrc", "sub/.codexes/x", "environment.md", ".agent/x"] {
            assert_eq!(on.verdict("Write", &serde_json::json!({ "file_path": name })), Verdict::Allow(t.p("home/proj").join(name)), "{name}");
        }
    }

    /// Security L2 of #233: the list is read on the whole real path, like `command_profile` does. A chat whose folder is
    /// itself a `.github`, `.vscode` or `.husky` (or sits under one, or is named like an instructions file) asks for
    /// every write in it, so the card and the profile agree.
    #[test]
    fn a_folder_that_sits_in_a_write_protected_place_asks_for_every_write() {
        let t = Tree::new("judge-in-github");
        for place in ["repo/.github", "repo/.VSCODE/sub", "repo/.husky", "repo/.githubs/.github"] {
            fs::create_dir_all(t.p(&format!("home/{place}/deep"))).unwrap();
            let folder = fs::canonicalize(t.p(&format!("home/{place}"))).unwrap();
            let judge = Judge::new(folder.clone(), t.deny(), true);
            for name in ["x.txt", "deep/new.txt", "ci.yml"] {
                let input = serde_json::json!({ "file_path": name });
                assert_eq!(judge.verdict("Write", &input), Verdict::Ask(folder.join(name)), "{place} {name}");
            }
        }
        // a look-alike folder is ordinary: the same files are written with no card
        fs::create_dir_all(t.p("home/repo/.githubs/ok")).unwrap();
        let folder = fs::canonicalize(t.p("home/repo/.githubs/ok")).unwrap();
        let judge = Judge::new(folder.clone(), t.deny(), true);
        assert_eq!(judge.verdict("Write", &serde_json::json!({ "file_path": "x.txt" })), Verdict::Allow(folder.join("x.txt")));
    }

    /// S18 B10: the account dir keeps every chat's turns, notes included. No file tool of a folder chat gets there, in any
    /// spelling: the full path, `~`, `../`, a glob, or a link in the folder (a file link, a folder link, a link to a link,
    /// a relative link from a subfolder).
    #[test]
    fn read_grep_and_glob_never_reach_the_account_dir_however_the_path_is_written() {
        let t = Tree::new("b10");
        let acct = t.p("home/Library/Application Support/app/acct");
        fs::write(acct.join("projects/s.jsonl"), "<thoth_notes>").unwrap();
        let proj = t.folder();
        symlink(&acct, proj.join("acct_link")).unwrap();
        symlink(acct.join("projects/s.jsonl"), proj.join("acct_file_link")).unwrap();
        symlink(proj.join("acct_link"), proj.join("chain")).unwrap();
        symlink("../Library/Application Support/app/acct", proj.join("rel_link")).unwrap();
        symlink("../../Library/Application Support/app/acct", proj.join("sub/deep_link")).unwrap();
        let judge = Judge::new(proj, t.deny(), true);
        let a = acct.display().to_string();
        let protected = Verdict::Deny("This place is protected and cannot be used.");
        // a path as written: every tool that takes one
        for raw in [
            a.clone(),
            format!("{a}/projects/s.jsonl"),
            format!("{a}/.credentials.json"),
            format!("{a}/projects/../tmp"),
            "../Library/Application Support/app/acct/projects/s.jsonl".to_owned(),
            "sub/../../Library/Application Support/app/acct".to_owned(),
            "acct_link".to_owned(),
            "acct_link/projects/s.jsonl".to_owned(),
            "acct_file_link".to_owned(),
            "chain/projects".to_owned(),
            "rel_link/projects/s.jsonl".to_owned(),
            "sub/deep_link/projects".to_owned(),
            "./sub/../acct_link/projects".to_owned(),
        ] {
            assert_eq!(judge.verdict("Read", &serde_json::json!({ "file_path": raw })), protected, "Read {raw}");
            assert_eq!(judge.verdict("Grep", &serde_json::json!({ "pattern": "notes", "path": raw })), protected, "Grep {raw}");
            assert_eq!(judge.verdict("Grep", &serde_json::json!({ "pattern": "notes", "file_path": raw })), protected, "Grep {raw}");
            assert_eq!(judge.verdict("Glob", &serde_json::json!({ "pattern": "*", "path": raw })), protected, "Glob {raw}");
        }
        // `~` is never expanded: refused as outside, with or without a pattern
        for raw in ["~/Library/Application Support/app/acct", "~", "~/Library/Application Support/app/acct/projects/s.jsonl"] {
            for (tool, input) in [("Read", serde_json::json!({ "file_path": raw })), ("Grep", serde_json::json!({ "pattern": "x", "path": raw })), ("Glob", serde_json::json!({ "pattern": raw }))] {
                assert!(matches!(judge.verdict(tool, &input), Verdict::Deny(_)), "{tool} {raw}");
            }
        }
        // a glob that names the place (absolute or climbing out) is judged by its literal folder
        for pattern in [format!("{a}/**/*.jsonl"), format!("{a}/projects/*"), "../Library/Application Support/app/acct/**".to_owned(), "sub/../../Library/**".to_owned()] {
            assert_eq!(judge.verdict("Glob", &serde_json::json!({ "pattern": pattern })), protected, "Glob {pattern}");
        }
        // a glob with no path (or none that names a place) is not judged by a folder at all: it is simply not allowed without an
        // approval. This checks only that refusal, not what the CLI's own search would follow through a link
        for pattern in ["acct_link/**/*.jsonl", "**/*.jsonl", "chain/*"] {
            assert!(matches!(judge.verdict("Glob", &serde_json::json!({ "pattern": pattern })), Verdict::Deny(_)), "{pattern}");
        }
    }

    #[test]
    fn a_link_with_a_protected_name_asks_by_both_names() {
        let t = Tree::new("m1");
        let proj = t.folder();
        for dir in ["docs", "tools/hooks"] {
            fs::create_dir_all(proj.join(dir)).unwrap();
        }
        fs::write(proj.join("docs/ai.md"), "x").unwrap();
        fs::write(proj.join("tools/hooks/pre-commit"), "x").unwrap();
        symlink("docs/ai.md", proj.join("AGENTS.md")).unwrap();
        symlink("tools/hooks", proj.join(".husky")).unwrap();
        // a link to a place outside the folder: refused anyway, and never listed
        symlink(t.p("other/o.txt"), proj.join("CLAUDE.md")).unwrap();
        let judge = Judge::new(proj.clone(), t.deny(), true);
        let ask = |raw: &str| judge.verdict("Write", &serde_json::json!({ "file_path": raw }));
        // by the name as written (the link is followed to an ordinary file, but the name is protected)
        assert_eq!(ask("AGENTS.md"), Verdict::Ask(proj.join("docs/ai.md")));
        assert_eq!(ask(".husky/pre-commit"), Verdict::Ask(proj.join("tools/hooks/pre-commit")));
        assert_eq!(ask(".husky/new-hook"), Verdict::Ask(proj.join("tools/hooks/new-hook")));
        // by the other name: the real file is the target of a protected link
        assert_eq!(ask("docs/ai.md"), Verdict::Ask(proj.join("docs/ai.md")));
        assert_eq!(ask("tools/hooks/pre-commit"), Verdict::Ask(proj.join("tools/hooks/pre-commit")));
        assert_eq!(ask("tools/hooks/brand-new"), Verdict::Ask(proj.join("tools/hooks/brand-new")));
        assert_eq!(ask("./sub/../docs/ai.md"), Verdict::Ask(proj.join("docs/ai.md")));
        // links the root listing cannot know (a nested one, or one made after the chat opened) are still caught by the written name
        fs::write(proj.join("docs/nested.md"), "x").unwrap();
        fs::write(proj.join("docs/other.md"), "x").unwrap();
        symlink("../docs/nested.md", proj.join("sub/AGENTS.md")).unwrap();
        symlink("docs/other.md", proj.join("CLAUDE.local.md")).unwrap();
        assert_eq!(ask("sub/AGENTS.md"), Verdict::Ask(proj.join("docs/nested.md")));
        assert_eq!(ask("CLAUDE.local.md"), Verdict::Ask(proj.join("docs/other.md")));
        // ... and by the real name they are the documented residual: nothing knows that the target is protected
        assert_eq!(ask("docs/nested.md"), Verdict::Allow(proj.join("docs/nested.md")));
        // neighbours that no protected name leads to stay free
        fs::remove_file(proj.join("CLAUDE.local.md")).unwrap();
        assert_eq!(ask("docs/other.md"), Verdict::Allow(proj.join("docs/other.md")));
        assert_eq!(ask("tools/notes.txt"), Verdict::Allow(proj.join("tools/notes.txt")));
        assert_eq!(ask("a.txt"), Verdict::Allow(proj.join("a.txt")));
        // the link to the outside is not in the list; the list holds the two places inside the folder
        let mut listed = protected_link_targets(&proj).unwrap().write;
        listed.sort();
        assert_eq!(listed, vec![proj.join("docs/ai.md"), proj.join("tools/hooks")]);
    }

    #[test]
    fn an_unreadable_root_makes_every_write_ask() {
        let t = Tree::new("m1-unsure");
        let proj = t.folder();
        assert!(protected_link_targets(&proj).unwrap().write.is_empty());
        assert!(protected_link_targets(&proj.join("a.txt")).is_err()); // not a folder: the listing fails
        let judge = Judge::new(proj.join("a.txt"), t.deny(), true);
        // not knowing the links makes every ordinary file ask; knowing them does not
        assert!(judge.asks_every_time(&proj.join("sub/f.txt")));
        assert!(!Judge::new(proj.clone(), t.deny(), true).asks_every_time(&proj.join("sub/f.txt")));
    }

    #[test]
    fn the_target_of_a_link_with_a_banned_name_is_not_read_but_a_protected_name_stays_readable() {
        let t = Tree::new("i2");
        let proj = t.folder();
        fs::write(proj.join("secrets.txt"), "k").unwrap();
        fs::write(proj.join("ai.md"), "x").unwrap();
        fs::create_dir_all(proj.join("vault")).unwrap();
        fs::write(proj.join("vault/key"), "k").unwrap();
        symlink("secrets.txt", proj.join(".env")).unwrap();
        symlink("vault", proj.join(".envrc.local")).unwrap();
        symlink("ai.md", proj.join("AGENTS.md")).unwrap();
        let judge = Judge::new(proj.clone(), t.deny(), true);
        let denied = Verdict::Deny("This place is protected and cannot be used.");
        for raw in ["secrets.txt", ".env", "./sub/../secrets.txt", "vault/key", ".envrc.local/key", "vault"] {
            for (tool, input) in [
                ("Read", serde_json::json!({ "file_path": raw })),
                ("Grep", serde_json::json!({ "pattern": "k", "path": raw })),
                ("Glob", serde_json::json!({ "pattern": "*", "path": raw })),
                ("Write", serde_json::json!({ "file_path": raw })),
            ] {
                assert_eq!(judge.verdict(tool, &input), denied, "{tool} {raw}");
            }
        }
        // a write-protected name is not secret: its target is only asked about, and a read is not refused by this rule
        assert_eq!(judge.verdict("Write", &serde_json::json!({ "file_path": "ai.md" })), Verdict::Ask(proj.join("ai.md")));
        assert_ne!(judge.verdict("Read", &serde_json::json!({ "file_path": "ai.md" })), denied);
        assert_ne!(judge.verdict("Grep", &serde_json::json!({ "pattern": "x", "path": "ai.md" })), denied);
        let found = protected_link_targets(&proj).unwrap();
        let mut secret = found.secret.clone();
        secret.sort();
        assert_eq!(secret, vec![proj.join("secrets.txt"), proj.join("vault")]);
        assert_eq!(found.write.len(), 3);
    }

}

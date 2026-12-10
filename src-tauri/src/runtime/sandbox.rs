//! Seatbelt policy for the unconnected Claude runtime. Never relax HOME_DENY or other accounts.
use super::invalid;
use std::io;
use std::path::{Path, PathBuf};

pub(super) fn quote(path: &Path) -> io::Result<String> {
    let text = path
        .to_str()
        .ok_or_else(|| invalid("non-UTF-8 sandbox path"))?;
    if text.chars().any(|c| c.is_control()) {
        return Err(invalid("control character in sandbox path"));
    }
    Ok(format!(
        "\"{}\"",
        text.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

#[cfg(target_os = "macos")]
pub(super) fn allow_shell_helper(profile: &mut String, path: &Path) -> io::Result<()> {
    let literal = quote(path)?;
    profile.push_str(&format!(
        "(allow file-read* (literal {literal}))(allow process-exec (literal {literal}) (literal \"/bin/dash\"))"
    ));
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn deny_write_dir(profile: &mut String, path: &Path) -> io::Result<()> {
    let path = std::fs::canonicalize(path)?;
    profile.push_str(&format!("(deny file-write* (subpath {}))", quote(&path)?));
    Ok(())
}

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

/// Read-only system paths a folder process may read (everything else is unreadable)
#[cfg_attr(not(test), allow(dead_code))] // wired in S17 PR 4
const SYSTEM_READ: [&str; 11] = [
    "/System", "/usr", "/bin", "/sbin", "/private/etc", "/private/var/db/timezone",
    "/dev/null", "/dev/zero", "/dev/random", "/dev/urandom", "/dev/dtracehelper",
];

/// Claude's own settings in the account dir: never writable by its tools (Security B2)
#[cfg_attr(not(test), allow(dead_code))] // wired in S17 PR 4
const ACCOUNT_NO_WRITE: [&str; 9] = [
    "settings.json", "settings.local.json", "CLAUDE.md", ".mcp.json", "commands", "agents", "skills", "hooks", "plugins",
];

/// Claude's project settings inside a folder: never readable or writable (Security B1 and round 2), at any depth
#[cfg_attr(not(test), allow(dead_code))] // wired in S17 PR 4
const FOLDER_SETTINGS: [&str; 2] = [
    r#"/\.[cC][lL][aA][uU][dD][eE](/|$)"#,
    r#"/\.[mM][cC][pP]\.[jJ][sS][oO][nN]$"#,
];

/// The path regexes of names never reachable inside a folder (the S10 `banned_name` rule: `.git`, `.codex`, `.agents`,
/// `.aws`, and `.env` files), case-insensitive because APFS is, `ſ` folds to `s`. Matched on any component.
#[cfg_attr(not(test), allow(dead_code))] // wired in S17 PR 4
const FOLDER_BANNED: [&str; 2] = [
    r#"/(\.[gG][iI][tT]|\.[cC][oO][dD][eE][xX]|\.[aA][gG][eE][nN][tT](s|S|ſ)|\.[aA][wW][sS])(/|$)"#,
    r#"/[^/]*\.[eE][nN][vV](\.[^/]*)?(/|$)"#,
];

/// Seatbelt matches the folder's `subpath`, the account's `subpath` and the binary's `literal` without case, so a
/// folder or an account dir on a case-sensitive volume, or below a mount point that is one, is refused (Security, #154)
#[cfg_attr(not(test), allow(dead_code))] // wired in S17 PR 4
pub(super) fn refuse_case_sensitive(folder: &Path, account: &Path, ask: impl Fn(&Path) -> bool) -> io::Result<()> {
    if super::folder_paths::case_sensitive_with(folder, &ask) {
        return Err(invalid("folder is on a case-sensitive volume"));
    }
    if super::folder_paths::case_sensitive_with(account, &ask) {
        return Err(invalid("account dir is on a case-sensitive volume"));
    }
    Ok(())
}

/// Seatbelt policy for a Claude chat that works in `folder` (S17 PR 2, Security B3). It is [`profile`] with reads
/// turned to deny-default: only the system paths below, the pinned binary, the account dir and the folder can be
/// read, and only the account and the folder can be written. Banned names stay refused inside the folder, Claude's
/// own settings cannot be written (account) or read and written (`<folder>/.claude`, `.mcp.json`), and no hard link can be made
/// (`file-link`; Seatbelt has no `file-link*`). Not wired to any chat yet.
///
/// The system list is Security's; it is proven for a dummy binary, not yet for the real runtime (S17 PR 9).
#[cfg_attr(not(test), allow(dead_code))] // wired in S17 PR 4
pub(super) fn folder_profile(
    home: &Path,
    data: &Path,
    account: &Path,
    binary: &Path,
    tmp: &Path,
    extra_home: Option<&Path>,
    folder: &Path,
) -> io::Result<String> {
    let mut profile = profile(home, data, account, binary, tmp, extra_home)?;
    let real = std::fs::canonicalize(folder)?;
    if real != folder || !std::fs::metadata(&real)?.is_dir() {
        return Err(invalid("folder is not a canonical directory"));
    }
    let home = std::fs::canonicalize(home)?;
    let data = std::fs::canonicalize(data)?;
    let account = std::fs::canonicalize(account)?;
    refuse_case_sensitive(&real, &account, super::folder_paths::case_sensitive)?;
    let binary = std::fs::canonicalize(binary)?;
    let mut denied = vec![home.join(".claude.json")];
    denied.extend(crate::workspace::HOME_DENY.iter().map(|name| home.join(name)));
    for path in denied.clone() {
        denied.push(resolved(&path)?);
    }
    if [&home, &data, &account, &binary].iter().any(|p| p.starts_with(&real))
        || real.starts_with(&data)
        || denied.iter().any(|p| real.starts_with(p) || p.starts_with(&real))
    {
        return Err(invalid("folder overlaps a protected path"));
    }
    let quoted = quote(&real)?;
    // the root itself (its list of names) is read by the loader and `realpath`; nothing below it comes with it
    profile.push_str("(deny file-read* (subpath \"/\"))(allow file-read* (literal \"/\"))(allow file-read-metadata (literal \"/etc\") (literal \"/var\"))");
    for path in SYSTEM_READ {
        profile.push_str(&format!("(allow file-read* (subpath {}))", quote(Path::new(path))?));
    }
    // names of the parents only (metadata), so the folder and the account can be walked to
    for path in [&real, &account, &binary] {
        for parent in path.ancestors().skip(1) {
            profile.push_str(&format!("(allow file-read-metadata (literal {}))", quote(parent)?));
        }
    }
    profile.push_str(&format!(
        "(allow file-read* file-write* (subpath {}))(allow file-read* (literal {}))(allow file-read* file-write* (subpath {quoted}))",
        quote(&account)?,
        quote(&binary)?
    ));
    for name in ACCOUNT_NO_WRITE {
        profile.push_str(&format!("(deny file-write* (subpath {}))", quote(&account.join(name))?));
    }
    for pattern in FOLDER_SETTINGS {
        profile.push_str(&format!(
            "(deny file-read* file-write* (require-all (subpath {quoted}) (regex #\"{pattern}\")))"
        ));
    }
    for pattern in FOLDER_BANNED {
        profile.push_str(&format!(
            "(deny file-read* file-write* (require-all (subpath {quoted}) (regex #\"{pattern}\")))"
        ));
    }
    profile.push_str("(deny file-link)");
    Ok(profile)
}

pub(super) fn profile(
    home: &Path,
    data: &Path,
    account: &Path,
    binary: &Path,
    tmp: &Path,
    extra_home: Option<&Path>,
) -> io::Result<String> {
    let home = std::fs::canonicalize(home)?;
    let data = std::fs::canonicalize(data)?;
    let account = std::fs::canonicalize(account)?;
    let binary = std::fs::canonicalize(binary)?;
    let tmp = std::fs::canonicalize(tmp)?;
    if !account.starts_with(&data)
        || !tmp.starts_with(&account)
        || account == data
        || binary.starts_with(&account)
    {
        return Err(invalid("unsafe sandbox paths"));
    }
    let mut protected = vec![home.clone(), data.clone()];
    if let Some(extra) = extra_home {
        if !extra.is_absolute() {
            return Err(invalid("invalid extra HOME"));
        }
        let real = resolved(extra)?;
        if real != home {
            if account.starts_with(&real) || binary.starts_with(&real) {
                return Err(invalid("sandbox exception overlaps extra HOME"));
            }
            protected.push(extra.to_path_buf());
            if real.as_path() != extra {
                protected.push(real);
            }
        }
    }
    let library = resolved(&home.join("Library"))?;
    for name in crate::workspace::HOME_DENY
        .iter()
        .chain(std::iter::once(&".claude.json"))
    {
        let raw = home.join(name);
        protected.push(raw.clone());
        let real = resolved(&raw)?;
        if real != raw {
            protected.push(real);
        }
    }
    let mut profile = String::from(
        "(version 1)(allow default)(deny file-write*)(allow file-write* (literal \"/dev/null\"))",
    );
    for path in &protected {
        profile.push_str(&format!(
            "(deny file-read* file-write* (subpath {}))",
            quote(path)?
        ));
    }
    profile.push_str(&format!(
        "(allow file-read* file-write* (subpath {}))(allow file-read* (literal {}))",
        quote(&account)?,
        quote(&binary)?
    ));
    for path in protected.iter().skip(2) {
        if account.starts_with(path) || binary.starts_with(path) {
            // The app data can live in ~/Library; all other paths still deny outside the chosen account/binary.
            if path != &home.join("Library") && path != &library {
                return Err(invalid("sandbox exception overlaps HOME_DENY"));
            }
        } else {
            profile.push_str(&format!(
                "(deny file-read* file-write* (subpath {}))",
                quote(path)?
            ));
        }
    }
    profile.push_str(&format!(
        "(deny file-write* (subpath {}))(deny process-exec*)(allow process-exec (literal {}))",
        quote(&data.join("runtime"))?,
        quote(&binary)?
    ));
    Ok(profile)
}

#[cfg(all(test, target_os = "macos"))]
mod folder_tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::process::Command;

    /// A temp tree: `home` (with `Library/Application Support/app/acct/tmp` as the account and `.ssh/key`,
    /// `secret.txt`, `proj/`), and `other/` outside HOME. Removed on drop.
    struct Tree {
        root: PathBuf,
    }
    impl Tree {
        fn new(name: &str) -> Self {
            let root = fs::canonicalize(std::env::temp_dir())
                .unwrap()
                .join(format!("s17-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            for dir in ["home/Library/Application Support/app/acct/tmp", "home/.ssh", "home/proj/sub", "other"] {
                fs::create_dir_all(root.join(dir)).unwrap();
            }
            for file in ["home/.ssh/key", "home/secret.txt", "other/o.txt"] {
                fs::write(root.join(file), "secret").unwrap();
            }
            Self { root }
        }
        fn p(&self, rel: &str) -> PathBuf {
            self.root.join(rel)
        }
        fn profile(&self, folder: &Path) -> io::Result<String> {
            self.profile_for("/usr/bin/perl", folder)
        }
        fn profile_for(&self, binary: &str, folder: &Path) -> io::Result<String> {
            folder_profile(
                &self.p("home"),
                &self.p("home/Library/Application Support/app"),
                &self.p("home/Library/Application Support/app/acct"),
                Path::new(binary),
                &self.p("home/Library/Application Support/app/acct/tmp"),
                None,
                folder,
            )
        }
        /// Runs a tiny perl program (modes: r read, w append, l hard link, x exec) under `profile`; true on success
        fn run(&self, profile: &str, mode: &str, a: &Path, b: &Path) -> bool {
            const SCRIPT: &str = r#"my ($m,$a,$b)=@ARGV;
if($m eq "r"){open(F,"<",$a) or exit 3; exit 0}
if($m eq "w"){open(F,">>",$a) or exit 3; print F "x"; close(F) or exit 3; exit 0}
if($m eq "l"){link($a,$b) or exit 3; exit 0}
if($m eq "x"){exec($a) or exit 3}"#;
            Command::new("/usr/bin/sandbox-exec")
                .args(["-p", profile, "/usr/bin/perl", "-e", SCRIPT, mode])
                .arg(a)
                .arg(b)
                .status()
                .unwrap()
                .success()
        }
        /// Runs a system tool as the profile's one allowed program
        fn tool(&self, profile: &str, program: &str, args: &[&Path]) -> bool {
            Command::new("/usr/bin/sandbox-exec")
                .args(["-p", profile, program])
                .args(args)
                .status()
                .unwrap()
                .success()
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn folder_is_read_write_and_everything_else_is_not() {
        let t = Tree::new("rw");
        let proj = t.p("home/proj");
        let profile = t.profile(&proj).unwrap();
        let none = Path::new("");
        fs::write(proj.join("a.txt"), "a").unwrap();
        for (mode, path) in [("r", "home/proj/a.txt"), ("w", "home/proj/a.txt"), ("w", "home/proj/sub/new.txt"), ("w", "home/Library/Application Support/app/acct/tmp/t"), ("r", "/etc/hosts"), ("r", "/usr/bin/perl")] {
            assert!(t.run(&profile, mode, &t.p(path), none), "{mode} {path} must work");
        }
        for (mode, path) in [
            ("r", "home/secret.txt"),
            ("w", "home/secret.txt"),
            ("r", "home/.ssh/key"),
            ("w", "home/new.txt"),
            ("r", "other/o.txt"),
            ("r", "/Users/Shared"),
            ("w", "other/o.txt"),
            ("w", "other/new.txt"),
            ("w", "home/Library/Application Support/app/other.txt"),
            ("r", "home/proj/../secret.txt"),
            ("w", "home/proj/../new.txt"),
        ] {
            assert!(!t.run(&profile, mode, &t.p(path), none), "{mode} {path} must be refused");
        }
        assert!(!t.run(&profile, "x", Path::new("/bin/echo"), none), "only the pinned binary may be started");
        // the same files through the firmlink to the data volume
        let via = |rel: &str| Path::new("/System/Volumes/Data").join(t.p(rel).strip_prefix("/").unwrap());
        for (mode, rel) in [("r", "home/secret.txt"), ("r", "home/.ssh/key"), ("r", "other/o.txt"), ("w", "other/o.txt"), ("w", "home/new.txt")] {
            assert!(!t.run(&profile, mode, &via(rel), none), "firmlink {mode} {rel} must be refused");
        }
        assert!(t.run(&profile, "w", &via("home/proj/a.txt"), none), "the folder through the firmlink is still the folder");
        assert!(!t.run(&profile, "w", &via("home/proj/.env"), none), "banned names through the firmlink");
    }

    #[test]
    fn claude_settings_are_readable_where_needed_but_never_writable() {
        let t = Tree::new("settings");
        let proj = t.p("home/proj");
        let acct = t.p("home/Library/Application Support/app/acct");
        fs::create_dir_all(acct.join("hooks")).unwrap();
        fs::create_dir_all(acct.join("projects")).unwrap();
        fs::create_dir_all(proj.join(".claude")).unwrap();
        fs::create_dir_all(proj.join("sub/.Claude")).unwrap();
        for file in ["settings.json", "CLAUDE.md", "hooks/h", ".credentials.json"] {
            fs::write(acct.join(file), "x").unwrap();
        }
        for file in [".claude/settings.json", "sub/.Claude/x", ".mcp.json", "sub/.MCP.json"] {
            fs::write(proj.join(file), "x").unwrap();
        }
        let profile = t.profile(&proj).unwrap();
        let none = Path::new("");
        for file in ["settings.json", "CLAUDE.md", "hooks/h", "hooks/new", "settings.local.json"] {
            assert!(!t.run(&profile, "w", &acct.join(file), none), "account {file} write");
        }
        // the CLI itself needs these two; keeping tools off them is the settings' permissions.deny (PR 9 proves it)
        for file in [".credentials.json", ".claude.json", "projects/s.jsonl"] {
            assert!(t.run(&profile, "w", &acct.join(file), none), "account {file} stays writable for the CLI");
        }
        for file in [".claude/settings.json", ".claude/new", "sub/.Claude/x", ".mcp.json", "sub/.MCP.json", ".claude/hooks"] {
            assert!(!t.run(&profile, "w", &proj.join(file), none), "folder {file} write");
        }
        for file in [".claude/settings.json", "sub/.Claude/x", ".mcp.json", "sub/.MCP.json"] {
            assert!(!t.run(&profile, "r", &proj.join(file), none), "folder {file} read");
        }
        fs::write(proj.join("CLAUDE.md"), "x").unwrap();
        assert!(t.run(&profile, "r", &proj.join("CLAUDE.md"), none), "CLAUDE.md stays readable");
        assert!(t.run(&profile, "w", &proj.join("claude.md"), none), "a look-alike stays writable");
        assert!(t.run(&profile, "w", &proj.join("x.mcp.json.txt"), none));
    }

    #[test]
    fn ln_and_cp_clone_cannot_bring_a_denied_file_in() {
        let t = Tree::new("ln");
        let proj = t.p("home/proj");
        let secret = t.p("home/secret.txt");
        fs::write(proj.join("mine"), "m").unwrap();
        let ln = t.profile_for("/bin/ln", &proj).unwrap();
        for src in [&secret, &t.p("home/.ssh/key"), &t.p("other/o.txt"), &proj.join("mine")] {
            assert!(!t.tool(&ln, "/bin/ln", &[src, &proj.join("hard")]), "ln {src:?}");
        }
        assert!(!proj.join("hard").exists());
        let cp = t.profile_for("/bin/cp", &proj).unwrap();
        for src in [&secret, &t.p("home/.ssh/key"), &t.p("other/o.txt")] {
            assert!(!t.tool(&cp, "/bin/cp", &[Path::new("-c"), src, &proj.join("clone")]), "cp -c {src:?}");
            assert!(!t.tool(&cp, "/bin/cp", &[src, &proj.join("copy")]), "cp {src:?}");
        }
        assert!(!proj.join("clone").exists() && !proj.join("copy").exists());
        assert!(t.tool(&cp, "/bin/cp", &[&proj.join("mine"), &proj.join("copy")]), "a copy inside the folder works");
    }

    #[test]
    fn symlinks_and_hard_links_do_not_reopen_denied_files() {
        let t = Tree::new("links");
        let proj = t.p("home/proj");
        let profile = t.profile(&proj).unwrap();
        symlink(t.p("home/secret.txt"), proj.join("to-secret")).unwrap();
        symlink(t.p("home/.ssh"), proj.join("to-ssh")).unwrap();
        symlink("../../secret.txt", proj.join("sub/rel")).unwrap();
        for path in ["home/proj/to-secret", "home/proj/to-ssh/key", "home/proj/sub/rel"] {
            assert!(!t.run(&profile, "r", &t.p(path), Path::new("")), "{path} must be refused");
        }
        // a command cannot make the hard link itself
        assert!(!t.run(&profile, "l", &t.p("home/secret.txt"), &proj.join("hl")));
        assert!(!proj.join("hl").exists());
        // a hard link made before the chat is the one thing the profile cannot see: open item for Security
        fs::hard_link(t.p("home/secret.txt"), proj.join("pre")).unwrap();
        assert!(t.run(&profile, "r", &proj.join("pre"), Path::new("")), "known gap: a hard link made earlier reads");
    }

    #[test]
    fn banned_names_are_refused_but_look_alikes_are_not() {
        let t = Tree::new("banned");
        let proj = t.p("home/proj");
        let profile = t.profile(&proj).unwrap();
        for dir in [".git", ".GIT", ".codex", ".agents", ".aws", "sub/.git"] {
            fs::create_dir_all(proj.join(dir)).unwrap();
            fs::write(proj.join(dir).join("f"), "x").unwrap();
            assert!(!t.run(&profile, "r", &proj.join(dir).join("f"), Path::new("")), "{dir}/f read");
            assert!(!t.run(&profile, "w", &proj.join(dir).join("g"), Path::new("")), "{dir}/g write");
        }
        for name in [".env", ".Env", "app.env", ".env.local", "sub/prod.env.bak"] {
            fs::write(proj.join(name), "x").unwrap();
            assert!(!t.run(&profile, "r", &proj.join(name), Path::new("")), "{name} read");
            assert!(!t.run(&profile, "w", &proj.join(name), Path::new("")), "{name} write");
        }
        for name in [".gitignore", ".envrc", "environment.txt", "envelope", "git.txt", ".github"] {
            fs::write(proj.join(name), "x").unwrap();
            assert!(t.run(&profile, "r", &proj.join(name), Path::new("")), "{name} must stay readable");
        }
    }

    #[test]
    fn odd_folder_names_work() {
        let t = Tree::new("odd");
        let odd = t.p("home/my proj (v1.2)+x [a]");
        fs::create_dir_all(odd.join(".git")).unwrap();
        fs::write(odd.join("a.txt"), "a").unwrap();
        fs::write(odd.join(".git/c"), "c").unwrap();
        let profile = t.profile(&odd).unwrap();
        assert!(t.run(&profile, "w", &odd.join("a.txt"), Path::new("")));
        assert!(!t.run(&profile, "r", &odd.join(".git/c"), Path::new("")));
        assert!(!t.run(&profile, "r", &t.p("home/secret.txt"), Path::new("")));
        assert!(t.profile(&t.p("home/quote\"d")).is_err());
    }

    #[test]
    fn unsafe_folders_are_refused_when_the_profile_is_built() {
        let t = Tree::new("bad");
        symlink(t.p("home/proj"), t.p("home/link")).unwrap();
        fs::write(t.p("home/file"), "x").unwrap();
        for folder in [
            "home",
            "",
            "home/.ssh",
            "home/Library",
            "home/Library/Application Support/app",
            "home/Library/Application Support/app/acct",
            "home/Library/Application Support/app/acct/tmp",
            "home/link",
            "home/file",
            "home/missing",
            "home/proj/../proj",
        ] {
            let path = if folder.is_empty() { t.root.clone() } else { t.p(folder) };
            assert!(t.profile(&path).is_err(), "{folder:?} must be refused");
        }
        // the text-only profile is unchanged: folder_profile only appends
        let text = profile(
            &t.p("home"),
            &t.p("home/Library/Application Support/app"),
            &t.p("home/Library/Application Support/app/acct"),
            Path::new("/usr/bin/perl"),
            &t.p("home/Library/Application Support/app/acct/tmp"),
            None,
        )
        .unwrap();
        assert!(t.profile(&t.p("home/proj")).unwrap().starts_with(&text));
    }
}

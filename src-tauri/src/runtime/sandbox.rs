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

pub(super) use super::folder_paths::resolved;

/// Read-only system paths a folder process may read (everything else is unreadable)
const SYSTEM_READ: [&str; 11] = [
    "/System", "/usr", "/bin", "/sbin", "/private/etc", "/private/var/db/timezone",
    "/dev/null", "/dev/zero", "/dev/random", "/dev/urandom", "/dev/dtracehelper",
];

/// Claude's own settings in the account dir: never writable by its tools (Security B2)
const ACCOUNT_NO_WRITE: [&str; 9] = [
    "settings.json", "settings.local.json", "CLAUDE.md", ".mcp.json", "commands", "agents", "skills", "hooks", "plugins",
];

/// Claude's project settings inside a folder: never readable or writable (Security B1 and round 2), at any depth
const FOLDER_SETTINGS: [&str; 2] = [
    r#"/\.[cC][lL][aA][uU][dD][eE](/|$)"#,
    r#"/\.[mM][cC][pP]\.[jJ][sS][oO][nN]$"#,
];

/// The path regexes of names never reachable inside a folder (the S10 `banned_name` rule: `.git`, `.codex`, `.agents`,
/// `.aws`, and `.env` files, and `.envrc` with any suffix (`.envrc.local`), S21 L4: it often holds `export …_SECRET=…` and the `.env` rule misses it),
/// case-insensitive because APFS is, `ſ` folds to `s`. Matched on any component.
const FOLDER_BANNED: [&str; 3] = [
    r#"/(\.[gG][iI][tT]|\.[cC][oO][dD][eE][xX]|\.[aA][gG][eE][nN][tT](s|S|ſ)|\.[aA][wW][sS])(/|$)"#,
    r#"/[^/]*\.[eE][nN][vV](\.[^/]*)?(/|$)"#,
    r#"/\.[eE][nN][vV][rR][cC](\.[^/]*)?(/|$)"#,
];

// The write-protected list (`PROTECTED_NAMES`, `PROTECTED_TREES`, `write_protected`) lives in `workspace::guard`: the card, the
// judge of `Edit` and `Write` and this profile all read the same one.
pub(crate) use crate::workspace::{PROTECTED_NAMES, PROTECTED_TREES};
#[cfg(test)]
use crate::workspace::write_protected;

/// The Seatbelt regex of one lower-case ASCII name as a path component: every letter in both cases, `ſ` for `s`
fn component_regex(name: &str) -> String {
    let mut out = String::from("/");
    for c in name.chars() {
        match c {
            '.' => out.push_str("\\."),
            's' => out.push_str("(s|S|ſ)"),
            c if c.is_ascii_lowercase() => out.extend(['[', c, c.to_ascii_uppercase(), ']']),
            c => out.push(c),
        }
    }
    out.push_str("(/|$)");
    out
}

/// Seatbelt matches the folder's `subpath`, the account's `subpath` and the binary's `literal` without case, so a
/// folder, an account dir or the pinned binary on a case-sensitive volume, or below a mount point that is one, is
/// refused (Security, #154)
pub(super) fn refuse_case_sensitive(folder: &Path, account: &Path, binary: &Path, ask: impl Fn(&Path) -> bool) -> io::Result<()> {
    if super::folder_paths::case_sensitive_with(folder, &ask) {
        return Err(invalid("folder is on a case-sensitive volume"));
    }
    if super::folder_paths::case_sensitive_with(account, &ask) {
        return Err(invalid("account dir is on a case-sensitive volume"));
    }
    if super::folder_paths::case_sensitive_with(binary, &ask) {
        return Err(invalid("runtime binary is on a case-sensitive volume"));
    }
    Ok(())
}

/// Seatbelt policy for a Claude chat that works in `folder` (S17 PR 2, Security B3). It is [`profile`] with reads
/// turned to deny-default: only the system paths below, the pinned binary, the account dir and the folder can be
/// read, and only the account and the folder can be written. Banned names stay refused inside the folder, Claude's
/// own settings cannot be written (account) or read and written (`<folder>/.claude`, `.mcp.json`), and no hard link can be made
/// (`file-link`; Seatbelt has no `file-link*`). Every Claude folder chat runs under it (S17).
///
/// The system list is Security's; it is proven for a dummy binary, not yet for the real runtime (S17 PR 9).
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
    let binary = std::fs::canonicalize(binary)?;
    refuse_case_sensitive(&real, &account, &binary, super::folder_paths::case_sensitive)?;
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
    system_read(&mut profile)?;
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
    folder_denies(&mut profile, &quoted);
    link_denies(&mut profile, &real)?;
    profile.push_str("(deny file-link)");
    Ok(profile)
}

/// Deny-default reads, then the system paths: `/` itself (its list of names is read by the loader and `realpath`; nothing
/// below it comes with it), [`SYSTEM_READ`], and `/usr/local` denied again with only `bin` and `share` back ([`usr_local`])
fn system_read(profile: &mut String) -> io::Result<()> {
    profile.push_str("(deny file-read* (subpath \"/\"))(allow file-read* (literal \"/\"))(allow file-read-metadata (literal \"/etc\") (literal \"/var\"))");
    for path in SYSTEM_READ {
        profile.push_str(&format!("(allow file-read* (subpath {}))", quote(Path::new(path))?));
    }
    usr_local(profile, Path::new("/usr/local"))
}

/// `local` (`/usr/local`) is denied again right after `/usr` is allowed, and only its `bin` and `share` are allowed
/// back, because `/usr` alone would open `/usr/local/etc` and `/usr/local/var` on an Intel-layout Mac (Security L1). A
/// test passes a dummy tree.
fn usr_local(profile: &mut String, local: &Path) -> io::Result<()> {
    profile.push_str(&format!(
        "(deny file-read* (subpath {}))(allow file-read-metadata (literal {}))",
        quote(local)?,
        quote(local)?
    ));
    for name in ["bin", "share"] {
        profile.push_str(&format!("(allow file-read* (subpath {}))", quote(&local.join(name))?));
    }
    Ok(())
}

/// A protected name of the root that is a link to a place inside the folder: Seatbelt checks the resolved path, so the
/// target is denied too (a file, or a whole tree): written for a protected name, read and written for a banned name or
/// `.envrc*` (Security M1 and I2 of #236). Read again each time a profile is built; an error is an error, never a weaker profile
fn link_denies(profile: &mut String, real: &Path) -> io::Result<()> {
    let found = super::folder_paths::protected_link_targets(real)?;
    for target in &found.write {
        let access = if found.secret.contains(target) { "file-read* file-write*" } else { "file-write*" };
        profile.push_str(&format!("(deny {access} (subpath {}))", quote(target)?));
    }
    // A folder between the root and a target cannot be moved or removed: renaming `config` to `c2` would make the link
    // `.env -> config/secret.env` point at nothing, and the file could be reached by its new path (Security L1 of #236)
    let mut above = std::collections::BTreeSet::new();
    for target in &found.write {
        for dir in target.ancestors().skip(1).take_while(|dir| *dir != real && dir.starts_with(real)) {
            above.insert(dir.to_path_buf());
        }
    }
    for dir in &above {
        profile.push_str(&format!("(deny file-write-unlink (literal {}))", quote(dir)?));
    }
    Ok(())
}

/// Names refused inside the folder, read and write: Claude's own settings, the banned names and `.envrc`
fn folder_denies(profile: &mut String, quoted: &str) {
    for pattern in FOLDER_SETTINGS.iter().chain(FOLDER_BANNED.iter()) {
        profile.push_str(&format!(
            "(deny file-read* file-write* (require-all (subpath {quoted}) (regex #\"{pattern}\")))"
        ));
    }
}

/// The only Mach services a command may look up (Security M1; five names, each with a reason): logging and the
/// notification centre that libSystem and most tools talk to. Not on the list, on purpose: `cfprefsd` (it writes
/// another domain's preferences for the caller), `distributed_notifications` (a post reaches every GUI app of the user),
/// `dnssd` (DNS is a way out with the network denied), the pasteboard, the window server, launch services,
/// `SecurityServer` and `tccd`. A name is added only with a test that needs it.
const COMMAND_MACH: [&str; 5] = [
    "com.apple.system.logger",
    "com.apple.logd",
    "com.apple.logd.events",
    "com.apple.diagnosticd",
    "com.apple.system.notification_center",
];

/// What a command may write besides the folder and its temp
const COMMAND_DEV_WRITE: [&str; 5] = ["/dev/null", "/dev/zero", "/dev/random", "/dev/urandom", "/dev/dtracehelper"];

/// More system paths the `/bin/sh`, `python3`, `git` and `make` shims need (found by probe)
const COMMAND_READ: [&str; 3] = ["/Library/Developer/CommandLineTools", "/private/var/select", "/private/var/db/xcode_select_link"];

/// The tool trees (read only, the owner's decision 2026-12-15): a short list of folders, never `/opt/homebrew` as a whole,
/// so `etc`, `var`, `Caskroom` and `Library` stay closed. (`/usr/local/bin` and `share` come with [`system_read`].)
const COMMAND_TOOLS: [&str; 8] = [
    "/opt/homebrew/bin", "/opt/homebrew/sbin", "/opt/homebrew/opt", "/opt/homebrew/Cellar", "/opt/homebrew/lib",
    "/opt/homebrew/share", "/opt/homebrew/include", "/opt/homebrew/Frameworks",
];

/// Two files by literal path: node reads one of them at start
const COMMAND_TOOL_FILES: [&str; 2] = ["/opt/homebrew/etc/openssl@3/openssl.cnf", "/opt/homebrew/etc/openssl@4/openssl.cnf"];

/// Seatbelt policy for one command of a Claude folder chat (S21 PR 2; `sandbox-exec -p <profile> /bin/sh -c <command>`).
/// Everything is allowed first, then: no network, no outside world (Launch Services, Apple Events, Mach services but
/// five, IOKit, preferences), writes only to the folder and `tmp` (the per-command temp, `<data>/command-tmp/<random>`,
/// private to the user), reads deny-default (system, the pinned tool trees, the folder, the temp), the folder's denied
/// names read and write (`.claude`, `.mcp.json`, `.git` and friends, `.env`, `.envrc`), the shared write-protected list
/// ([`PROTECTED_NAMES`], [`PROTECTED_TREES`]) write, no hard link, no new symbolic link (Security M4), and no signal to
/// another process (with `setsid` at the start, Security M2). A folder that is not safe, a case-sensitive volume or a bad
/// temp is an error, never a weaker profile. Used by `command::run` for the commands of a Claude folder chat, which every build runs since the S21 flip.
#[allow(dead_code)]
pub(super) fn command_profile(home: &Path, data: &Path, account: &Path, tmp: &Path, folder: &Path) -> io::Result<String> {
    command_profile_with(home, data, account, tmp, folder, super::folder_paths::case_sensitive)
}

fn command_profile_with(home: &Path, data: &Path, account: &Path, tmp: &Path, folder: &Path, ask: impl Fn(&Path) -> bool) -> io::Result<String> {
    use std::os::unix::fs::MetadataExt;
    let real = std::fs::canonicalize(folder)?;
    if real != folder || !std::fs::metadata(&real)?.is_dir() {
        return Err(invalid("folder is not a canonical directory"));
    }
    let home = std::fs::canonicalize(home)?;
    let data = std::fs::canonicalize(data)?;
    let account = std::fs::canonicalize(account)?;
    let tmp_real = std::fs::canonicalize(tmp)?;
    let tmp_meta = std::fs::metadata(&tmp_real)?;
    let data_meta = std::fs::metadata(&data)?;
    if tmp_real != tmp
        || !tmp_meta.is_dir()
        || tmp_real.parent() != Some(data.join("command-tmp").as_path())
        || tmp_meta.mode() & 0o077 != 0
        || tmp_meta.uid() != data_meta.uid()
    {
        return Err(invalid("command temp is not a private directory under command-tmp"));
    }
    if [&real, &account, &tmp_real].iter().any(|p| super::folder_paths::case_sensitive_with(p, &ask)) {
        return Err(invalid("folder, account or temp is on a case-sensitive volume"));
    }
    let runtime = data.join("runtime");
    let mut denied = vec![home.join(".claude.json")];
    denied.extend(crate::workspace::HOME_DENY.iter().map(|name| home.join(name)));
    for path in denied.clone() {
        denied.push(resolved(&path)?);
    }
    if [&home, &data, &account, &runtime].iter().any(|p| p.starts_with(&real))
        || real.starts_with(&data)
        || tmp_real.starts_with(&real)
        || real.starts_with(&tmp_real)
        || denied.iter().any(|p| real.starts_with(p) || p.starts_with(&real))
    {
        return Err(invalid("folder overlaps a protected path"));
    }
    let quoted = quote(&real)?;
    let mut profile = String::from("(version 1)(allow default)(deny network*)");
    profile.push_str("(deny lsopen)(deny appleevent-send)(deny mach-lookup)(deny mach-register)(deny iokit-open)");
    profile.push_str("(deny user-preference-write)(deny user-preference-read)");
    for name in COMMAND_MACH {
        profile.push_str(&format!("(allow mach-lookup (global-name {}))", quote(Path::new(name))?));
    }
    profile.push_str(&format!("(deny file-write*)(allow file-write* (subpath {quoted}) (subpath {}))", quote(&tmp_real)?));
    for path in COMMAND_DEV_WRITE {
        profile.push_str(&format!("(allow file-write* (literal {}))", quote(Path::new(path))?));
    }
    system_read(&mut profile)?;
    let mut walk: std::collections::BTreeSet<&Path> = std::collections::BTreeSet::new();
    for path in COMMAND_READ.iter().chain(COMMAND_TOOLS.iter()) {
        profile.push_str(&format!("(allow file-read* (subpath {}))", quote(Path::new(path))?));
        walk.insert(Path::new(path));
    }
    for path in COMMAND_TOOL_FILES {
        profile.push_str(&format!("(allow file-read* (literal {}))", quote(Path::new(path))?));
        walk.insert(Path::new(path));
    }
    profile.push_str(&format!("(allow file-read* (subpath {quoted}) (subpath {}))", quote(&tmp_real)?));
    // names of the parents only (metadata), so the folder, the temp, the system paths and the tool trees can be walked to
    walk.extend(SYSTEM_READ.iter().map(Path::new));
    walk.insert(&real);
    walk.insert(&tmp_real);
    let mut parents: std::collections::BTreeSet<&Path> = std::collections::BTreeSet::new();
    for path in walk {
        parents.extend(path.ancestors().skip(1));
    }
    for parent in parents {
        profile.push_str(&format!("(allow file-read-metadata (literal {}))", quote(parent)?));
    }
    folder_denies(&mut profile, &quoted);
    for name in PROTECTED_NAMES.iter().chain(PROTECTED_TREES.iter()) {
        profile.push_str(&format!("(deny file-write* (require-all (subpath {quoted}) (regex #\"{}\")))", component_regex(name)));
    }
    // a protected name of the root that is a link to a place inside the folder: Seatbelt checks the resolved path, so the
    // target is denied too (a file, or a whole tree). Read again for every command; an error is an error, never a weaker profile
    link_denies(&mut profile, &real)?;
    profile.push_str("(deny file-link)(deny file-write-create (vnode-type SYMLINK))(deny signal (target others))");
    Ok(profile)
}

/// More Mach services a server needs for the network it is allowed (DNS and the system's trust store), on top of
/// [`COMMAND_MACH`]. Proven with a real server at S27 PR C, not before.
const SERVER_MACH: [&str; 4] = [
    "com.apple.dnssd.service",
    "com.apple.SystemConfiguration.configd",
    "com.apple.SystemConfiguration.DNSConfiguration",
    "com.apple.trustd",
];

/// Seatbelt policy for one MCP server of a Claude folder chat (S27 PR 1, Security rule 8 and G3). The network is on (the
/// card of every call is the guard); everything else is as narrow as a command's: no Launch Services, Apple Events,
/// IOKit, preferences, and only the Mach services above. Reads are deny-default: the system paths, `read` (the runtime's
/// install folder and the server's own files, each a canonical path the caller has checked) and `private` (the server's
/// own home, caches and temp); the only place it may write is `private` (and `/dev/null` and friends). No work folder, no
/// account, no home: nothing else is on the list, and the caller refuses a path that overlaps them. No hard link, no new
/// symbolic link, no signal to another process.
pub(crate) fn server_profile(read: &[PathBuf], private: &Path) -> io::Result<String> {
    for path in read.iter().map(PathBuf::as_path).chain([private]) {
        if std::fs::canonicalize(path)? != path {
            return Err(invalid("server path is not canonical"));
        }
    }
    let mut profile = String::from("(version 1)(allow default)");
    profile.push_str("(deny lsopen)(deny appleevent-send)(deny mach-lookup)(deny mach-register)(deny iokit-open)");
    profile.push_str("(deny user-preference-write)(deny user-preference-read)");
    for name in COMMAND_MACH.iter().chain(SERVER_MACH.iter()) {
        profile.push_str(&format!("(allow mach-lookup (global-name {}))", quote(Path::new(name))?));
    }
    profile.push_str(&format!("(deny file-write*)(allow file-write* (subpath {}))", quote(private)?));
    for path in COMMAND_DEV_WRITE {
        profile.push_str(&format!("(allow file-write* (literal {}))", quote(Path::new(path))?));
    }
    system_read(&mut profile)?;
    profile.push_str(&format!("(allow file-read* (subpath {}))", quote(private)?));
    let mut walk: std::collections::BTreeSet<&Path> = std::collections::BTreeSet::new();
    for path in read {
        // a system folder is already readable, and allowing it again would reopen what `usr_local` shut (the last rule wins)
        if SYSTEM_READ.iter().any(|s| path.starts_with(s)) && !path.starts_with("/usr/local") {
            continue;
        }
        profile.push_str(&format!("(allow file-read* (subpath {}))", quote(path)?));
        walk.insert(path);
    }
    walk.insert(private);
    // names of the parents only (metadata), so the allowed paths can be walked to
    let mut parents: std::collections::BTreeSet<&Path> = std::collections::BTreeSet::new();
    for path in walk {
        parents.extend(path.ancestors().skip(1));
    }
    for parent in parents {
        profile.push_str(&format!("(allow file-read-metadata (literal {}))", quote(parent)?));
    }
    profile.push_str("(deny file-link)(deny file-write-create (vnode-type SYMLINK))(deny signal (target others))");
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
    use std::path::PathBuf;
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

    /// S26 I10: the owner's `~/.claude/CLAUDE.md` is sent to Claude by the app, so a Claude folder chat must not be
    /// able to read or change it, while the app's private notes file (in the account folder) stays readable
    #[test]
    fn s26_a_claude_folder_chat_cannot_touch_the_owners_claude_md_but_reads_its_notes_file() {
        let t = Tree::new("owner-claude-md");
        let proj = t.p("home/proj");
        let acct = t.p("home/Library/Application Support/app/acct");
        fs::create_dir_all(t.p("home/.claude")).unwrap();
        fs::write(t.p("home/.claude/CLAUDE.md"), "owner").unwrap();
        let notes = crate::memory::prompt_file::write(&acct, "notes").unwrap();
        assert!(notes.starts_with(&acct));
        let profile = t.profile(&proj).unwrap();
        let none = Path::new("");
        let owner = t.p("home/.claude/CLAUDE.md");
        assert!(!t.run(&profile, "r", &owner, none), "read");
        assert!(!t.run(&profile, "w", &owner, none), "append");
        assert!(!t.run(&profile, "w", &t.p("home/.claude/other.md"), none), "a new file next to it");
        assert_eq!(fs::read_to_string(&owner).unwrap(), "owner");
        assert!(t.run(&profile, "r", &notes, none), "the notes file is readable by the chat's own CLI");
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
        // `.envrc` often holds `export …_SECRET=…`; the `.env` rule misses it (S21 L4): unreadable and unwritable too
        for name in [".envrc", ".ENVRC", ".Envrc", "sub/.envrc", ".envrc.local", ".ENVRC.Local", "sub/.envrc.bak"] {
            fs::write(proj.join(name), "x").unwrap();
            assert!(!t.run(&profile, "r", &proj.join(name), Path::new("")), "{name} read");
            assert!(!t.run(&profile, "w", &proj.join(name), Path::new("")), "{name} write");
        }
        for name in [".gitignore", ".envrcx", "my.envrc", "environment.txt", "envelope", "git.txt", ".github"] {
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
            "home/Library/Application Support/app/notes", // S18 B3
            "home/Library/Application Support/app/transcripts",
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

    // ---- command_profile (S21 PR 2) ----

    use std::process::{Output, Stdio};

    impl Tree {
        /// The per-command temp: `<data>/command-tmp/c1`, mode 0700
        fn cmd_tmp(&self) -> PathBuf {
            use std::os::unix::fs::PermissionsExt;
            let dir = self.p("home/Library/Application Support/app/command-tmp/c1");
            fs::create_dir_all(&dir).unwrap();
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
            dir
        }
        fn cmd_profile(&self, folder: &Path) -> io::Result<String> {
            command_profile(
                &self.p("home"),
                &self.p("home/Library/Application Support/app"),
                &self.p("home/Library/Application Support/app/acct"),
                &self.cmd_tmp(),
                folder,
            )
        }
        /// `/bin/sh -c script sh args` under `profile`, in `folder`, with a clean environment (HOME and TMPDIR are the temp)
        fn sh(&self, profile: &str, folder: &Path, script: &str, args: &[&Path]) -> Output {
            Command::new("/usr/bin/sandbox-exec")
                .args(["-p", profile, "/bin/sh", "-c", script, "sh"])
                .args(args)
                .current_dir(folder)
                .env_clear()
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env("HOME", self.cmd_tmp())
                .env("TMPDIR", self.cmd_tmp())
                .stdin(Stdio::null())
                .output()
                .unwrap()
        }
        fn sh_ok(&self, profile: &str, folder: &Path, script: &str, args: &[&Path]) -> bool {
            self.sh(profile, folder, script, args).status.success()
        }
        /// The same without a sandbox: the test itself must work, or a refusal proves nothing
        fn plain_ok(&self, folder: &Path, script: &str, args: &[&Path]) -> bool {
            Command::new("/bin/sh")
                .args(["-c", script, "sh"])
                .args(args)
                .current_dir(folder)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success()
        }
        /// Works without a sandbox and fails with it
        fn refused(&self, profile: &str, folder: &Path, script: &str, arg: &Path) {
            assert!(self.plain_ok(folder, script, &[arg]), "`{script}` {arg:?} must work outside the sandbox (the test itself)");
            assert!(!self.sh_ok(profile, folder, script, &[arg]), "`{script}` {arg:?} must be refused");
        }
    }

    const READ: &str = r#"cat "$1" > /dev/null"#;
    const LIST: &str = r#"ls "$1" > /dev/null"#;
    const APPEND: &str = r#"echo x >> "$1""#;

    #[test]
    fn a_command_works_in_the_folder_and_its_temp_and_nowhere_else() {
        let t = Tree::new("c-rw");
        let proj = t.p("home/proj");
        let profile = t.cmd_profile(&proj).unwrap();
        let tmp = t.cmd_tmp();
        let data = t.p("home/Library/Application Support/app");
        let acct = data.join("acct");
        fs::write(proj.join("a.txt"), "a").unwrap();
        fs::write(acct.join("f"), "x").unwrap();
        assert!(t.sh_ok(&profile, &proj, r#"echo hi > b.txt && cat a.txt b.txt > sub/c.txt && echo t > "$TMPDIR/t" && cat "$TMPDIR/t" && mkdir d && rm b.txt"#, &[]));
        assert!(t.sh_ok(&profile, &proj, READ, &[Path::new("/etc/hosts")]), "system files read");
        assert!(t.sh_ok(&profile, &proj, r#"pwd >/dev/null && /usr/bin/true && /usr/bin/env >/dev/null && echo x > /dev/null"#, &[]));
        for file in ["home/secret.txt", "home/.ssh/key", "other/o.txt"] {
            t.refused(&profile, &proj, READ, &t.p(file));
            t.refused(&profile, &proj, APPEND, &t.p(file));
        }
        for dir in ["home", "home/.ssh", "other"] {
            t.refused(&profile, &proj, LIST, &t.p(dir));
        }
        for dir in [Path::new("/private/tmp"), Path::new("/Users/Shared"), acct.as_path(), data.as_path()] {
            t.refused(&profile, &proj, LIST, dir);
        }
        t.refused(&profile, &proj, READ, &acct.join("f"));
        t.refused(&profile, &proj, APPEND, &acct.join("f"));
        t.refused(&profile, &proj, APPEND, &tmp.parent().unwrap().join("other-command-file"));
        for file in ["home/new.txt", "other/new.txt", "home/Library/Application Support/app/new"] {
            assert!(!t.sh_ok(&profile, &proj, APPEND, &[&t.p(file)]), "{file} write");
            assert!(!t.p(file).exists(), "{file} was not made");
        }
        // `..`, a link out of the folder and the firmlink to the data volume
        assert!(!t.sh_ok(&profile, &proj, "cat ../secret.txt > /dev/null", &[]));
        assert!(!t.sh_ok(&profile, &proj, "echo x > ../new.txt", &[]));
        symlink(t.p("home/secret.txt"), proj.join("to-secret")).unwrap();
        symlink(t.p("home/.ssh"), proj.join("to-ssh")).unwrap();
        symlink(&tmp, proj.join("to-tmp")).unwrap();
        for path in ["to-secret", "to-ssh/key"] {
            assert!(!t.sh_ok(&profile, &proj, READ, &[&proj.join(path)]), "{path}");
        }
        assert!(t.sh_ok(&profile, &proj, APPEND, &[&proj.join("to-tmp/t2")]), "a link into the temp is the temp");
        let via = |rel: &str| Path::new("/System/Volumes/Data").join(t.p(rel).strip_prefix("/").unwrap());
        for rel in ["home/secret.txt", "home/.ssh/key", "other/o.txt"] {
            t.refused(&profile, &proj, READ, &via(rel));
        }
        assert!(t.sh_ok(&profile, &proj, APPEND, &[&via("home/proj/a.txt")]), "the folder through the firmlink is the folder");
        assert!(!t.sh_ok(&profile, &proj, APPEND, &[&via("home/proj/.env")]));
        // a program started from the folder runs under the same profile
        fs::write(proj.join("run.sh"), "#!/bin/sh\ncat \"$1\"\n").unwrap();
        assert!(!t.sh_ok(&profile, &proj, r#"chmod +x run.sh && ./run.sh "$1""#, &[&t.p("home/secret.txt")]));
    }

    #[test]
    fn a_command_has_no_network_and_no_way_to_the_outside_world() {
        let t = Tree::new("c-net");
        let proj = t.p("home/proj");
        let profile = t.cmd_profile(&proj).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port().to_string();
        let connect = r#"/usr/bin/perl -MIO::Socket::INET -e 'exit(IO::Socket::INET->new(PeerAddr => "127.0.0.1:$ARGV[0]", Timeout => 3) ? 0 : 3)' "$1""#;
        t.refused(&profile, &proj, connect, Path::new(&port));
        let dns = r#"/usr/bin/perl -MSocket=getaddrinfo -e 'my ($e) = getaddrinfo("example.com", "80"); exit($e ? 3 : 0)'"#;
        assert!(!t.sh_ok(&profile, &proj, dns, &[]), "getaddrinfo must fail (DNS is a way out)");
        // the pasteboard, Apple Events to another app, the keychain's preference list
        let clip = t.sh(&profile, &proj, "/usr/bin/pbpaste", &[]);
        assert!(!clip.status.success() && clip.stdout.is_empty(), "pbpaste");
        let events = r#"/usr/bin/osascript -e 'tell application "Finder" to get «class pnam» of every «class cdis»'"#;
        assert!(!t.sh_ok(&profile, &proj, events, &[]), "Apple Events to Finder");
        assert!(!t.sh_ok(&profile, &proj, "/usr/bin/security list-keychains", &[]), "security list-keychains");
        let text = &profile;
        for part in ["(deny network*)", "(deny lsopen)", "(deny appleevent-send)", "(deny mach-lookup)", "(deny mach-register)", "(deny iokit-open)", "(deny user-preference-write)", "(deny user-preference-read)"] {
            assert!(text.contains(part), "{part}");
        }
    }

    /// `name rc` for every Mach name, as `bootstrap_look_up` answers (0: found)
    const LOOK_UP: &str = r#"/usr/bin/python3 -c '
import ctypes, sys
lib = ctypes.CDLL(None)
port = ctypes.c_uint.in_dll(lib, "bootstrap_port").value
lib.bootstrap_look_up.argtypes = [ctypes.c_uint, ctypes.c_char_p, ctypes.POINTER(ctypes.c_uint)]
for name in sys.argv[1:]:
    out = ctypes.c_uint(0)
    print(name, lib.bootstrap_look_up(port, name.encode(), ctypes.byref(out)))
' "$@""#;

    fn look_ups(output: &Output) -> Vec<(String, bool)> {
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|l| l.split_once(' '))
            .map(|(name, rc)| (name.to_owned(), rc.trim() == "0"))
            .collect()
    }

    #[test]
    fn only_the_five_mach_names_can_be_looked_up() {
        let t = Tree::new("c-mach");
        let proj = t.p("home/proj");
        let profile = t.cmd_profile(&proj).unwrap();
        assert_eq!(profile.matches("(global-name ").count(), COMMAND_MACH.len());
        assert_eq!(COMMAND_MACH.len(), 5, "a name is added only with a test that needs it");
        let names = [
            "com.apple.cfprefsd.daemon", "com.apple.cfprefsd.agent", "com.apple.distributed_notifications@1v3",
            "com.apple.xpc.launchd.domain.pid", "com.apple.dnssd.service", "com.apple.pasteboard.1",
            "com.apple.windowserver.active", "com.apple.coreservices.launchservicesd", "com.apple.SecurityServer",
            "com.apple.securityd", "com.apple.tccd", "com.apple.tccd.system", "com.apple.lsd.mapdb", "com.apple.lsd.open",
            "com.apple.pboard", "com.apple.accessibility.AXBackBoard", "com.apple.coreservices.appleevents",
            "com.apple.system.logger", "com.apple.logd", "com.apple.logd.events", "com.apple.diagnosticd",
            "com.apple.system.notification_center",
        ];
        let args: Vec<&Path> = names.iter().map(Path::new).collect();
        if !t.plain_ok(&proj, "/usr/bin/python3 -c 0", &[]) {
            eprintln!("skipped: no python3 (Command Line Tools)");
            return;
        }
        let plain = Command::new("/bin/sh").args(["-c", LOOK_UP, "sh"]).args(&names).output().unwrap();
        let (plain, boxed) = (look_ups(&plain), look_ups(&t.sh(&profile, &proj, LOOK_UP, &args)));
        assert_eq!(boxed.len(), names.len(), "the probe ran under the profile");
        assert!(plain.iter().filter(|(_, found)| *found).count() >= 8, "the probe finds names outside the sandbox: {plain:?}");
        for ((name, outside), (_, inside)) in plain.iter().zip(&boxed) {
            if COMMAND_MACH.contains(&name.as_str()) {
                assert_eq!(outside, inside, "{name}: the five names stay as they are");
            } else {
                assert!(!inside, "{name} must not be reachable");
            }
        }
    }

    #[test]
    fn defaults_and_launchctl_change_nothing_from_inside() {
        let t = Tree::new("c-prefs");
        let proj = t.p("home/proj");
        let profile = t.cmd_profile(&proj).unwrap();
        // a preferences file of the test's own, outside the folder: `cfprefsd` writes it for the caller, so a sandbox that
        // lets the caller reach `cfprefsd` (or lets `defaults` write preferences) could change it (Security's probe)
        let domain = t.p("other/s21prefs");
        let file = t.p("other/s21prefs.plist");
        let domain = domain.to_str().unwrap();
        let defaults = |args: &[&str]| Command::new("/usr/bin/defaults").args(args).output().unwrap();
        assert!(defaults(&["write", domain, "k", "orig"]).status.success());
        assert!(file.exists(), "the test's own preferences file");
        let write = format!("/usr/bin/defaults write '{domain}' k new");
        assert!(!t.sh_ok(&profile, &proj, &write, &[]), "defaults write must fail");
        let read = defaults(&["read", domain, "k"]);
        assert_eq!(String::from_utf8_lossy(&read.stdout).trim(), "orig", "the value is unchanged");
        let read = t.sh(&profile, &proj, &format!("/usr/bin/defaults read '{domain}' k"), &[]);
        assert!(!read.status.success() || !String::from_utf8_lossy(&read.stdout).contains("orig"), "and cannot be read");
        // launchctl starts nothing: no job runs, so no file appears
        let label = format!("com.example.dev2s21.{}", std::process::id());
        let uid = String::from_utf8(Command::new("/usr/bin/id").arg("-u").output().unwrap().stdout).unwrap().trim().to_owned();
        let (submitted, booted) = (proj.join("submitted"), proj.join("booted"));
        let plist = format!(
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>Label</key><string>{label}b</string><key>ProgramArguments</key><array><string>/usr/bin/touch</string><string>{}</string></array><key>RunAtLoad</key><true/></dict></plist>",
            booted.display()
        );
        fs::write(proj.join("x.plist"), plist).unwrap();
        let submit = format!("/bin/launchctl submit -l {label} -- /usr/bin/touch '{}'", submitted.display());
        let boot = format!("/bin/launchctl bootstrap gui/{uid} '{}'", proj.join("x.plist").display());
        let started = t.sh_ok(&profile, &proj, &submit, &[]) | t.sh_ok(&profile, &proj, &boot, &[]);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let ran = submitted.exists() || booted.exists();
        // clean up whatever a failing profile would have started
        let _ = Command::new("/bin/launchctl").args(["remove", &label]).output();
        let _ = Command::new("/bin/launchctl").args(["bootout", &format!("gui/{uid}/{label}b")]).output();
        assert!(!ran && !started, "launchctl must start nothing (ran {ran}, accepted {started})");
    }

    #[test]
    fn usr_local_is_denied_again_but_bin_and_share_stay_readable() {
        let t = Tree::new("c-usr");
        // an Intel-layout tree: a `usr` with `lib` and a `local` with bin, share, etc and var
        let usr = t.p("other/usr");
        for dir in ["lib", "local/bin", "local/share", "local/etc", "local/var"] {
            fs::create_dir_all(usr.join(dir)).unwrap();
        }
        for file in ["lib/l", "local/bin/b", "local/share/s", "local/etc/e", "local/var/v"] {
            fs::write(usr.join(file), "x").unwrap();
        }
        let mut profile = String::from("(version 1)(allow default)");
        system_read(&mut profile).unwrap();
        profile.push_str(&format!("(allow file-read* (subpath {}))", quote(&usr).unwrap()));
        usr_local(&mut profile, &usr.join("local")).unwrap();
        for parent in usr.ancestors().skip(1) {
            profile.push_str(&format!("(allow file-read-metadata (literal {}))", quote(parent).unwrap()));
        }
        let none = Path::new("");
        for file in ["lib/l", "local/bin/b", "local/share/s"] {
            assert!(t.run(&profile, "r", &usr.join(file), none), "{file}");
        }
        for file in ["local/etc/e", "local/var/v"] {
            assert!(!t.run(&profile, "r", &usr.join(file), none), "{file} must be refused");
        }
        // the real profiles carry the same rules, and the real `/usr/local/{etc,var}` stay closed on this Mac
        let proj = t.p("home/proj");
        for profile in [t.cmd_profile(&proj).unwrap(), t.profile(&proj).unwrap()] {
            assert!(profile.contains("(deny file-read* (subpath \"/usr/local\"))"));
            for dir in ["bin", "share"] {
                assert!(profile.contains(&format!("(allow file-read* (subpath \"/usr/local/{dir}\"))")));
            }
            assert!(!profile.contains("(allow file-read* (subpath \"/usr/local\"))"));
        }
        let profile = t.cmd_profile(&proj).unwrap();
        for dir in ["/usr/local/etc", "/usr/local/var", "/usr/local/lib"] {
            if Path::new(dir).is_dir() {
                t.refused(&profile, &proj, LIST, Path::new(dir));
            }
        }
        if Path::new("/usr/local/bin").is_dir() {
            assert!(t.sh_ok(&profile, &proj, LIST, &[Path::new("/usr/local/bin")]));
        }
    }

    /// `sh -c script` as its own session leader (what PR 3 does with `setsid()` in `pre_exec`)
    fn session(t: &Tree, profile: &str, folder: &Path, script: &str, arg: &str) -> Output {
        Command::new("/usr/bin/sandbox-exec")
            .args(["-p", profile, "/usr/bin/perl", "-MPOSIX", "-e", "POSIX::setsid(); exec @ARGV", "/bin/sh", "-c", script, "sh", arg])
            .current_dir(folder)
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("HOME", t.cmd_tmp())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    #[test]
    fn a_command_in_its_own_session_cannot_signal_or_join_another_process() {
        let t = Tree::new("c-sig");
        let proj = t.p("home/proj");
        let profile = t.cmd_profile(&proj).unwrap();
        // another process of the same user, in its own session and group (as another chat's command would be)
        let mut other = Command::new("/usr/bin/perl")
            .args(["-MPOSIX", "-e", "POSIX::setsid(); exec 'sleep', '60'"])
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let pid = other.id().to_string();
        let alive = || Command::new("/bin/kill").args(["-0", &pid]).status().unwrap().success();
        assert!(alive());
        assert_eq!(session(&t, &profile, &proj, r#"kill -9 "$1""#, &pid).status.code(), Some(1), "kill of another process");
        assert!(alive());
        assert!(!session(&t, &profile, &proj, r#"kill -9 -- "-$1""#, &pid).status.success(), "kill of its group");
        assert!(alive());
        let join = r#"/usr/bin/perl -e 'exit(setpgid(0, $ARGV[0]) ? 0 : 3)' "$1" && kill -9 -- "-$1""#;
        assert!(!session(&t, &profile, &proj, join, &pid).status.success(), "setpgid into the other group");
        assert!(alive(), "still alive after a join attempt");
        // its own children are its own
        assert_eq!(session(&t, &profile, &proj, "sleep 30 & kill $!; wait $!; exit $?", "x").status.code(), Some(143));
        other.kill().unwrap();
        other.wait().unwrap();
    }

    #[test]
    fn a_command_cannot_make_a_symbolic_or_hard_link() {
        let t = Tree::new("c-ln");
        let proj = t.p("home/proj");
        let profile = t.cmd_profile(&proj).unwrap();
        let tmp = t.cmd_tmp();
        fs::write(proj.join("plain"), "p").unwrap();
        let tmp_arg = tmp.join("l");
        assert!(!t.sh_ok(&profile, &proj, r#"ln -s plain "$1""#, &[&proj.join("l")]), "ln -s in the folder");
        assert!(!t.sh_ok(&profile, &proj, r#"ln -s /etc/hosts "$1""#, &[&tmp_arg]), "ln -s in the temp");
        assert!(!t.sh_ok(&profile, &proj, r#"ln -s ../secret.txt "$1""#, &[&proj.join("sub/up")]));
        assert!(!proj.join("l").exists() && !tmp_arg.exists() && !proj.join("sub/up").exists());
        assert!(t.sh_ok(&profile, &proj, r#"cp plain "$1" && mv "$1" "$1.moved" && echo y >> "$1.moved""#, &[&proj.join("copy")]), "plain files still work");
        assert!(!t.sh_ok(&profile, &proj, r#"ln plain "$1""#, &[&proj.join("hard")]), "a hard link");
        assert!(!t.sh_ok(&profile, &proj, r#"ln "$1" hard2"#, &[&t.p("home/secret.txt")]), "a hard link of an outside file");
        // a link that is already there cannot be moved or copied as a link
        symlink("plain", proj.join("old")).unwrap();
        assert!(!t.sh_ok(&profile, &proj, "mv old moved", &[]), "mv of a link");
        assert!(!t.sh_ok(&profile, &proj, "cp -P old copy1", &[]), "cp -P");
        assert!(!t.sh_ok(&profile, &proj, "cp -c -P old copy2", &[]), "cp -c -P");
        assert!(proj.join("old").is_symlink() && !proj.join("moved").exists());
        // known residual (Security N1, S21 PR 6): a link that already exists can be moved into place by renaming its parent
        fs::create_dir_all(proj.join("a")).unwrap();
        fs::create_dir_all(proj.join("b")).unwrap();
        symlink(t.p("other/o.txt"), proj.join("a/link")).unwrap();
        assert!(t.sh_ok(&profile, &proj, "mv b b_old && mv a b", &[]), "known residual: a parent rename moves an old link");
        assert!(proj.join("b/link").is_symlink());
    }

    #[test]
    fn banned_names_and_envrc_are_unreachable_to_a_command_too() {
        let t = Tree::new("c-banned");
        let proj = t.p("home/proj");
        let profile = t.cmd_profile(&proj).unwrap();
        for dir in [".git", ".GIT", ".codex", ".agents", ".agentſ", ".aws", "sub/.git", ".claude", "sub/.Claude"] {
            fs::create_dir_all(proj.join(dir)).unwrap();
            fs::write(proj.join(dir).join("f"), "x").unwrap();
            assert!(!t.sh_ok(&profile, &proj, READ, &[&proj.join(dir).join("f")]), "{dir}/f read");
            assert!(!t.sh_ok(&profile, &proj, APPEND, &[&proj.join(dir).join("g")]), "{dir}/g write");
        }
        for name in [".env", ".Env", "app.env", ".env.local", "sub/prod.env.bak", ".mcp.json", "sub/.MCP.json", ".envrc", ".ENVRC", ".Envrc", "sub/.envrc", ".envrc.local", ".ENVRC.Local", "sub/.envrc.bak"] {
            fs::write(proj.join(name), "x").unwrap();
            assert!(!t.sh_ok(&profile, &proj, READ, &[&proj.join(name)]), "{name} read");
            assert!(!t.sh_ok(&profile, &proj, APPEND, &[&proj.join(name)]), "{name} write");
        }
        for name in [".gitignore", "environment.txt", "envelope", "git.txt", ".envrcx", "my.envrc", "claude.json"] {
            fs::write(proj.join(name), "x").unwrap();
            assert!(t.sh_ok(&profile, &proj, READ, &[&proj.join(name)]), "{name} read");
            assert!(t.sh_ok(&profile, &proj, APPEND, &[&proj.join(name)]), "{name} write");
        }
    }

    #[test]
    fn the_shared_write_list_is_what_a_command_cannot_write() {
        let t = Tree::new("c-shared");
        let proj = t.p("home/proj");
        let profile = t.cmd_profile(&proj).unwrap();
        // one list: ASCII lower case names and dots only, so `component_regex` covers them
        for name in PROTECTED_NAMES.iter().chain(PROTECTED_TREES.iter()) {
            assert!(name.chars().all(|c| c.is_ascii_lowercase() || c == '.'), "{name}");
            assert!(profile.contains(&component_regex(name)), "{name} is in the profile");
        }
        let protected = [
            "AGENTS.md", "agents.MD", "sub/CLAUDE.md", "Claude.Local.md", "agents.override.md", "agentſ.md", "AGENTſ.OVERRIDE.md",
            ".envrc", ".ENVRC", ".github/dependabot.yml", ".github/actions/x/action.yml", ".GITHUB/x", ".GitHub/workflows/ci.yml",
            ".vscode/launch.json", ".VSCODE/tasks.json", ".husky/pre-commit", "sub/.husky/pre-commit",
        ];
        let free = [
            "agents.mdx", "my-agents.md", "claude.md.bak", ".githubx", "github/x", "vscode/x", "README.md", "src/main.rs",
            "agents.txt", "sub/husky/x", "claude.local.md.txt",
        ];
        for rel in protected {
            assert!(write_protected(Path::new(rel)), "{rel} is on the list");
            let file = proj.join(rel);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            if !file.is_dir() {
                fs::write(&file, "x").unwrap();
            }
            assert!(!t.sh_ok(&profile, &proj, APPEND, &[&file]), "{rel} write");
            assert!(!t.sh_ok(&profile, &proj, r#"echo x > "$1""#, &[&file]), "{rel} overwrite");
            assert!(!t.sh_ok(&profile, &proj, r#"rm -f "$1""#, &[&file]), "{rel} delete");
            assert!(file.exists(), "{rel} is still there");
            if rel.to_lowercase().ends_with(".envrc") {
                assert!(!t.sh_ok(&profile, &proj, READ, &[&file]), "{rel} read");
            } else {
                assert!(t.sh_ok(&profile, &proj, READ, &[&file]), "{rel} stays readable");
            }
        }
        for rel in free {
            assert!(!write_protected(Path::new(rel)), "{rel} is not on the list");
            let file = proj.join(rel);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            assert!(t.sh_ok(&profile, &proj, APPEND, &[&file]), "{rel} write");
        }
        // the whole tree and its parents: no new file, no rename in or out
        fs::create_dir_all(proj.join("x")).unwrap();
        fs::create_dir_all(proj.join("sub2")).unwrap();
        assert!(!t.sh_ok(&profile, &proj, "mv .github moved", &[]), "mv of a protected tree");
        assert!(!t.sh_ok(&profile, &proj, "mv x sub2/.GitHub", &[]), "a rename to a protected name");
        assert!(!t.sh_ok(&profile, &proj, "mkdir sub2/.husky", &[]), "a new protected tree");
        assert!(!t.sh_ok(&profile, &proj, "echo x > sub2/AGENTſ.md", &[]), "a new protected file, with ſ");
        assert!(!t.sh_ok(&profile, &proj, r#"mv "$1" sub/file.md"#, &[&proj.join("AGENTS.md")]), "mv of a protected file out");
        assert!(!t.sh_ok(&profile, &proj, "echo x > .github/new.yml", &[]), "a new file in a protected tree");
        assert!(proj.join(".github").is_dir() && !proj.join("moved").exists());
        // everything the judge asks about today is on the list (PR 6 widens the judge to the whole list)
        for rel in [
            ".github/workflows/ci.yml", ".vscode/tasks.json", "AGENTS.md", "a/CLAUDE.md", "CLAUDE.local.md", "agents.override.md",
            ".husky/pre-commit", ".envrc", "sub/.ENVRC", ".GitHub/Workflows/x.yml",
        ] {
            assert!(crate::workspace::approvals::asks_every_time(Path::new(rel)), "{rel} asks today");
            assert!(write_protected(Path::new(rel)), "{rel} asks today, so a command cannot write it");
        }
    }

    #[test]
    fn the_tool_trees_run_node_and_npm_but_stay_read_only() {
        let t = Tree::new("c-tools");
        let proj = t.p("home/proj");
        let profile = t.cmd_profile(&proj).unwrap();
        let node = Path::new("/opt/homebrew/opt/node@24/bin");
        if !node.join("node").exists() || !Path::new("/opt/homebrew/bin/pnpm").exists() {
            eprintln!("skipped: node@24 and pnpm are not on this machine");
            return;
        }
        fs::write(proj.join("package.json"), r#"{"name":"p","version":"1.0.0","scripts":{"test":"node -e 0","build":"node -e \"require('fs').writeFileSync('built','1')\""}}"#).unwrap();
        fs::create_dir_all(proj.join("node_modules/.bin")).unwrap();
        let path = "PATH=/opt/homebrew/opt/node@24/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin";
        assert!(t.sh_ok(&profile, &proj, &format!("{path} node -e 'console.log(1+1)'"), &[]), "node");
        assert!(t.sh_ok(&profile, &proj, &format!("{path} npm test"), &[]), "npm test");
        assert!(t.sh_ok(&profile, &proj, &format!("{path} npm run build"), &[]), "npm run");
        assert!(t.sh_ok(&profile, &proj, &format!("{path} pnpm run build"), &[]), "pnpm run");
        assert!(proj.join("built").exists());
        let install = format!("{path} npm install --no-audit --no-fund --fetch-retries=0 --fetch-timeout=3000 left-pad");
        assert!(!t.sh_ok(&profile, &proj, &install, &[]), "npm install fails: no network");
        // closed inside the Homebrew prefix, in HOME and in other tool homes
        let home = std::env::var("HOME").unwrap();
        for dir in ["/opt/homebrew/etc", "/opt/homebrew/var", "/opt/homebrew/Caskroom", "/opt/homebrew/Library", "/opt/anaconda3"] {
            if Path::new(dir).is_dir() {
                t.refused(&profile, &proj, LIST, Path::new(dir));
            }
        }
        for dir in [home.clone(), format!("{home}/.cargo"), format!("{home}/.bun"), format!("{home}/.ssh")] {
            if Path::new(&dir).is_dir() {
                t.refused(&profile, &proj, LIST, Path::new(&dir));
            }
        }
        if Path::new(&format!("{home}/.npmrc")).is_file() {
            t.refused(&profile, &proj, READ, Path::new(&format!("{home}/.npmrc")));
        }
        for cnf in ["/opt/homebrew/etc/openssl@3/openssl.cnf", "/opt/homebrew/etc/openssl@4/openssl.cnf"] {
            if Path::new(cnf).is_file() {
                assert!(t.sh_ok(&profile, &proj, READ, &[Path::new(cnf)]), "{cnf} is read by node");
            }
        }
        // no write into a tool tree (a later unsandboxed run would execute it)
        for file in ["/opt/homebrew/bin/.dev2-s21-probe", "/opt/homebrew/lib/.dev2-s21-probe", "/usr/local/bin/.dev2-s21-probe"] {
            let wrote = t.sh_ok(&profile, &proj, APPEND, &[Path::new(file)]);
            let _ = fs::remove_file(file);
            assert!(!wrote, "{file} must be refused");
        }
        // a credential helper on the tool path cannot reach the keychain from inside
        let helper = Path::new("/usr/local/bin/docker-credential-osxkeychain");
        if helper.exists() {
            let out = t.sh(&profile, &proj, r#""$1" list"#, &[helper]);
            assert!(!out.status.success() || out.stdout.len() <= 3, "a credential helper must list nothing");
        }
    }

    #[test]
    fn a_command_profile_is_refused_for_an_unsafe_folder_or_temp() {
        let t = Tree::new("c-bad");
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
            "home/Library/Application Support/app/command-tmp",
            "home/Library/Application Support/app/command-tmp/c1",
            "home/Library/Application Support/app/runtime",
            "home/Library/Application Support/app/notes",
            "home/link",
            "home/file",
            "home/missing",
            "home/proj/../proj",
        ] {
            let path = if folder.is_empty() { t.root.clone() } else { t.p(folder) };
            assert!(t.cmd_profile(&path).is_err(), "{folder:?} must be refused");
        }
        let proj = t.p("home/proj");
        assert!(t.cmd_profile(&proj).is_ok());
        let data = t.p("home/Library/Application Support/app");
        let acct = data.join("acct");
        let build = |tmp: &Path| command_profile(&t.p("home"), &data, &acct, tmp, &proj);
        // the temp: under command-tmp, owned by the user, private, real
        let bad = [data.join("acct/tmp"), t.p("other"), data.join("command-tmp"), data.join("command-tmp/c1/deeper"), t.p("home/proj/sub")];
        fs::create_dir_all(data.join("command-tmp/c1/deeper")).unwrap();
        for tmp in bad {
            assert!(build(&tmp).is_err(), "temp {tmp:?} must be refused");
        }
        let open = data.join("command-tmp/open");
        fs::create_dir_all(&open).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(build(&open).is_err(), "a temp others can read is refused");
        symlink(data.join("command-tmp/c1"), data.join("command-tmp/l")).unwrap();
        assert!(build(&data.join("command-tmp/l")).is_err(), "a link as the temp is refused");
        // a case-sensitive folder, account or temp: an error, never a weaker profile
        let tmp = t.cmd_tmp();
        for needle in [proj.clone(), acct.clone(), tmp.clone()] {
            let ask = |p: &Path| p == needle;
            let r = command_profile_with(&t.p("home"), &data, &acct, &tmp, &proj, ask);
            assert!(r.is_err(), "case-sensitive {needle:?}");
        }
    }

    #[test]
    fn a_protected_name_that_is_a_link_protects_what_it_points_to_in_a_command_too() {
        let t = Tree::new("c-links");
        let proj = t.p("home/proj");
        for dir in ["docs", "tools/hooks"] {
            fs::create_dir_all(proj.join(dir)).unwrap();
        }
        let (ai, hook, other) = (proj.join("docs/ai.md"), proj.join("tools/hooks/pre-commit"), proj.join("docs/other.md"));
        for file in [&ai, &hook, &other] {
            fs::write(file, "x").unwrap();
        }
        // before the links: an ordinary file is writable (the test itself works)
        let profile = t.cmd_profile(&proj).unwrap();
        assert!(t.sh_ok(&profile, &proj, APPEND, &[&ai]));
        assert!(t.sh_ok(&profile, &proj, APPEND, &[&hook]));
        assert!(t.sh_ok(&profile, &proj, r#"echo x > "$1/new""#, &[&proj.join("tools/hooks")]));
        std::os::unix::fs::symlink("docs/ai.md", proj.join("AGENTS.md")).unwrap();
        std::os::unix::fs::symlink("tools/hooks", proj.join(".husky")).unwrap();
        // the profile is built for each command: it now names both targets (a file, and a whole tree)
        let profile = t.cmd_profile(&proj).unwrap();
        assert!(profile.contains(&format!("(deny file-write* (subpath {}))", quote(&ai).unwrap())));
        assert!(profile.contains(&format!("(deny file-write* (subpath {}))", quote(&proj.join("tools/hooks")).unwrap())));
        // the target is refused by its ordinary name, and so is everything under the tree
        t.refused(&profile, &proj, APPEND, &ai);
        t.refused(&profile, &proj, APPEND, &hook);
        t.refused(&profile, &proj, r#"echo x > "$1/new""#, &proj.join("tools/hooks"));
        // through the link name too
        t.refused(&profile, &proj, APPEND, &proj.join("AGENTS.md"));
        t.refused(&profile, &proj, APPEND, &proj.join(".husky/pre-commit"));
        // the neighbours stay free, and the command still reads everything
        assert!(t.sh_ok(&profile, &proj, APPEND, &[&other]));
        assert!(t.sh_ok(&profile, &proj, READ, &[&ai]));
        assert!(t.sh_ok(&profile, &proj, READ, &[&hook]));
        // a link that leads outside the folder adds nothing (the folder boundary already refuses it)
        std::os::unix::fs::symlink(t.p("other/o.txt"), proj.join("CLAUDE.md")).unwrap();
        assert_eq!(t.cmd_profile(&proj).unwrap(), profile);
    }

    #[test]
    fn the_target_of_a_banned_name_link_is_not_read_by_a_command_or_the_cli_but_a_protected_name_stays_readable() {
        let t = Tree::new("c-secret-links");
        let proj = t.p("home/proj");
        for dir in ["docs", "vault"] {
            fs::create_dir_all(proj.join(dir)).unwrap();
        }
        let (secret, key, ai) = (proj.join("secrets.txt"), proj.join("vault/key"), proj.join("docs/ai.md"));
        for file in [&secret, &key, &ai] {
            fs::write(file, "x").unwrap();
        }
        let before = t.cmd_profile(&proj).unwrap();
        assert!(t.sh_ok(&before, &proj, READ, &[&secret]));
        assert!(t.run(&t.profile(&proj).unwrap(), "r", &secret, &secret));
        std::os::unix::fs::symlink("secrets.txt", proj.join(".env")).unwrap();
        std::os::unix::fs::symlink("vault", proj.join(".envrc.local")).unwrap();
        std::os::unix::fs::symlink("docs/ai.md", proj.join("AGENTS.md")).unwrap();
        let profile = t.cmd_profile(&proj).unwrap();
        // the target of a secret name is refused by its ordinary name, read and written; a tree with everything in it
        t.refused(&profile, &proj, READ, &secret);
        t.refused(&profile, &proj, APPEND, &secret);
        t.refused(&profile, &proj, READ, &key);
        t.refused(&profile, &proj, LIST, &proj.join("vault"));
        // through the link names too
        t.refused(&profile, &proj, READ, &proj.join(".env"));
        // the target of a write-protected name stays readable, and not writable
        assert!(t.sh_ok(&profile, &proj, READ, &[&ai]));
        t.refused(&profile, &proj, APPEND, &ai);
        // the CLI's own process is just as unable to read it: its Read tool has this wall
        let cli = t.profile(&proj).unwrap();
        assert!(!t.run(&cli, "r", &secret, &secret));
        assert!(!t.run(&cli, "r", &key, &key));
        assert!(!t.run(&cli, "w", &secret, &secret));
        assert!(t.run(&cli, "r", &ai, &ai));
        assert!(!t.run(&cli, "w", &ai, &ai));
    }

    #[test]
    fn a_folder_above_the_target_of_a_link_cannot_be_renamed_or_removed_by_a_command() {
        let t = Tree::new("c-link-parents");
        let proj = t.p("home/proj");
        for dir in ["config/deep", "docs", "free/inner"] {
            fs::create_dir_all(proj.join(dir)).unwrap();
        }
        let (secret, ai, other) = (proj.join("config/deep/secret.env"), proj.join("docs/ai.md"), proj.join("docs/other.md"));
        for file in [&secret, &ai, &other] {
            fs::write(file, "x").unwrap();
        }
        std::os::unix::fs::symlink("config/deep/secret.env", proj.join(".env")).unwrap();
        std::os::unix::fs::symlink("docs/ai.md", proj.join("AGENTS.md")).unwrap();
        let profile = t.cmd_profile(&proj).unwrap();
        let away = r#"mv "$1" "$1.x" && mv "$1.x" "$1""#;
        // a folder on the way to a target is not renamed (the name would be free for the same file under a new path); the
        // script puts the name back when it is allowed to run, so the tree is the same after each case
        for dir in [proj.join("config"), proj.join("config/deep"), proj.join("docs")] {
            t.refused(&profile, &proj, away, &dir);
        }
        // nor moved into another folder
        t.refused(&profile, &proj, r#"d=$(dirname "$1"); mv "$1" "$d/free/m" && mv "$d/free/m" "$1""#, &proj.join("config"));
        // the CLI's own process has the same wall (its profile is built by the same function)
        let cli = t.profile(&proj).unwrap();
        assert!(cli.contains(&format!("(deny file-write-unlink (literal {}))", quote(&proj.join("config")).unwrap())));
        // neighbours stay free: other files in the same folders, other folders, and the root itself is not on the list
        assert!(!profile.contains(&format!("(deny file-write-unlink (literal {}))", quote(&proj).unwrap())));
        assert!(t.sh_ok(&profile, &proj, r#"echo x > "$1/new""#, &[&proj.join("config")]));
        assert!(t.sh_ok(&profile, &proj, APPEND, &[&other]));
        assert!(t.sh_ok(&profile, &proj, away, &[&proj.join("free")]));
        assert!(t.sh_ok(&profile, &proj, away, &[&proj.join("free/inner")]));
        // the links keep pointing at the same files
        assert_eq!(fs::read_link(proj.join(".env")).unwrap(), Path::new("config/deep/secret.env"));
        assert!(secret.exists() && ai.exists());
    }

    #[test]
    fn the_command_profile_text_is_the_agreed_one() {
        let t = Tree::new("c-text");
        let proj = t.p("home/proj");
        let profile = t.cmd_profile(&proj).unwrap();
        assert!(profile.starts_with("(version 1)(allow default)(deny network*)"));
        for part in ["(deny file-link)", "(deny file-write-create (vnode-type SYMLINK))", "(deny signal (target others))", "(deny file-write*)"] {
            assert!(profile.contains(part), "{part}");
        }
        for name in COMMAND_MACH {
            assert!(profile.contains(&format!("(allow mach-lookup (global-name \"{name}\"))")), "{name}");
        }
        for name in ["cfprefsd", "distributed_notifications", "launchd.domain.pid", "dnssd", "pasteboard", "windowserver", "SecurityServer", "tccd"] {
            assert!(!profile.contains(name), "{name} is never allowed");
        }
        // writes only to the folder, the temp and the /dev files
        let writes: Vec<&str> = profile.match_indices("(allow file-write*").map(|(i, _)| &profile[i..]).map(|r| &r[..r.find("))").unwrap() + 2]).collect();
        assert_eq!(writes.len(), 1 + COMMAND_DEV_WRITE.len(), "{writes:?}");
        // HOME, the account, the data dir and /private/tmp are never allowed
        for path in [t.p("home"), t.p("home/Library/Application Support/app"), t.p("home/Library/Application Support/app/acct"), PathBuf::from("/private/tmp")] {
            assert!(!profile.contains(&format!("(allow file-read* (subpath {}))", quote(&path).unwrap())), "{path:?}");
        }
    }
}

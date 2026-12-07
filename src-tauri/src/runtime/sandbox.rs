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

fn resolved(path: &Path) -> io::Result<PathBuf> {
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

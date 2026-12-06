//! Rule 8: the path filter every grant goes through, and what a grant answer says.

use super::*;

// ---- rule 8: the path filter ----

/// The real path of `path`, also when it does not exist yet: its nearest existing folder's real path (links and
/// firmlinks resolved, such as /var → /private/var), with the rest added
pub(super) fn real_path(path: &Path) -> PathBuf {
    let mut rest = vec![];
    let mut at = path;
    loop {
        if let Ok(real) = std::fs::canonicalize(at) {
            return rest.iter().rev().fold(real, |p, part| p.join(part));
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                at = parent;
            }
            _ => return path.to_owned(),
        }
    }
}

/// A name or path as macOS's file system compares it (case-insensitive): lower case, and `ſ` (long s), which folds
/// to `s`, as `s`. Every name rule 8 checks is plain ASCII.
pub(super) fn fold(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).map(|c| if c == 'ſ' { 's' } else { c }).collect()
}

/// Names never granted, anywhere on a path (compared folded): Codex's protected folders, and `.env` files
pub(super) fn banned_name(name: &str) -> bool {
    let n = fold(name);
    [".git", ".codex", ".agents", ".aws"].contains(&n.as_str()) || n == ".env" || n.ends_with(".env") || n.contains(".env.")
}

/// `path` is `base` or lies under it, compared folded
pub(super) fn under_folded(path: &Path, base: &Path) -> bool {
    let fold_all = |p: &Path| p.components().map(|c| fold(&c.as_os_str().to_string_lossy())).collect::<Vec<_>>();
    fold_all(path).starts_with(&fold_all(base))
}

/// Read or write, as a grant asks
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Read,
    Write,
}

/// A path Codex asked for that [`Guard::path`] refused, as the screen shows it (plain text, cut) with why
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub path: String,
    pub access: Access,
    pub why: &'static str,
}

impl Refused {
    pub(super) fn add(list: &mut Vec<Self>, raw: &str, access: Access, why: &'static str) {
        let path = plain(raw);
        if !list.iter().any(|r| r.path == path && r.access == access) {
            list.push(Self { path, access, why });
        }
    }

    /// The Blocked line of a write refused with no card (S10 PR 4): `item` is unique in the turn
    pub fn activity(&self, item: String) -> Activity {
        Activity { item, kind: "blocked", phase: "completed", status: Some("declined".into()), detail: json!({ "path": self.path, "access": self.access, "why": self.why }) }
    }
}

/// One path that passed [`Guard::path`]: its real path, built by us
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
pub struct Grant {
    pub path: PathBuf,
    pub access: Access,
}

pub(super) type Checker = Box<dyn Fn(&Path) -> Result<PathBuf, FolderRefusal> + Send + Sync>;

/// Security rule 8: no path reaches Codex unless it passes here (a grant beneath a denied path can open it).
pub struct Guard {
    /// `check_folder` (rule 3), giving the folder's real path
    pub(super) check: Checker,
    /// The profile's deny list, real paths where they exist
    pub(super) deny: Vec<PathBuf>,
}

impl Guard {
    /// The app's guard: `check_folder` with the app's data and chats folders, and the deny list under the account's home
    pub fn new(app_data: &Path, chats: &Path) -> Result<Self, CodexError> {
        let home = crate::workspace::folder::account_home(crate::codex::user_id()).ok_or(CodexError::Unsafe("the home folder could not be found"))?;
        let (data, chat_dir) = (app_data.to_owned(), chats.to_owned());
        let check: Checker = Box::new(move |p| check_folder(p, &data, &chat_dir).map(|f| f.as_path().to_owned()));
        Ok(Self::with(check, &home, app_data))
    }

    pub(super) fn with(check: Checker, home: &Path, app_data: &Path) -> Self {
        let mut deny: Vec<PathBuf> = HOME_DENY.iter().map(|d| real_path(&home.join(d))).collect();
        deny.push(real_path(app_data));
        let mut seen = HashSet::new();
        deny.retain(|p| seen.insert(p.clone())); // a key twice would make the profile's TOML invalid
        Self { check, deny }
    }

    /// The deny list (for the profile)
    pub fn deny(&self) -> &[PathBuf] {
        &self.deny
    }

    /// A chat's folder (rule 3), as its real path
    pub fn folder(&self, path: &Path) -> Result<PathBuf, FolderRefusal> {
        (self.check)(path)
    }

    /// One path Codex asked for, or `None`. It must be absolute and plain (no `.` or `..`), with no symbolic link
    /// anywhere on it, and name a file: an existing regular file, or a new one in an existing folder. Folders are never
    /// granted (a folder grant would open its `.git` and `.env` files). The file's folder must pass `check_folder`, and
    /// the file must not be or lie under the deny list, a `.git`, `.codex`, `.agents` or `.aws` folder, or be a `.env`
    /// file, compared without case (as macOS compares names). The answer is built from the real folder path and the
    /// file name.
    pub fn path(&self, raw: &str, access: Access) -> Option<Grant> {
        self.check_path(raw, access).ok()
    }

    /// [`Guard::path`], saying why a path is refused: a stable name for the screen, which has the words (S10 PR 4:
    /// a write refused with no card shows a Blocked line). `not_plain`, `link`, `no_folder`, `not_file`, `protected`,
    /// or the folder's [`crate::workspace::folder::FolderRefusal::code`] (`not_owned` for /Users/Shared, owned by root).
    pub fn check_path(&self, raw: &str, access: Access) -> Result<Grant, &'static str> {
        let path = Path::new(raw);
        // checked on the text: Path drops "." and doubled or trailing slashes before anyone sees them
        let plain = raw.strip_prefix('/').is_some_and(|rest| rest.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != ".."));
        if !plain || path.components().any(|c| !matches!(c, Component::RootDir | Component::Normal(_))) {
            return Err("not_plain");
        }
        let (Some(name), Some(parent)) = (path.file_name(), path.parent()) else { return Err("not_plain") };
        let mut at = PathBuf::new();
        for part in parent.components() {
            at.push(part);
            match std::fs::symlink_metadata(&at) {
                Ok(meta) if meta.file_type().is_symlink() => return Err("link"),
                Ok(_) => {}
                Err(_) => return Err("no_folder"),
            }
        }
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.file_type().is_file() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Ok(meta) if meta.file_type().is_symlink() => return Err("link"),
            _ => return Err("not_file"), // a folder or anything else
        }
        let folder = (self.check)(parent).map_err(FolderRefusal::code)?;
        let real = folder.join(name);
        if real.to_str().is_none() {
            return Err("not_plain"); // the answer is JSON text
        }
        // folded: on macOS `.ENV` and `.Git` are the same files as `.env` and `.git`
        let overlaps = |d: &PathBuf| under_folded(&real, d) || under_folded(d, &real);
        if real.components().any(|c| banned_name(&c.as_os_str().to_string_lossy())) || self.deny.iter().any(overlaps) {
            return Err("protected");
        }
        Ok(Grant { path: real, access })
    }

    /// The grants of a permission request (`permissions` of `item/permissions/requestApproval`, or a command's
    /// `additionalPermissions`): only `fileSystem.entries` of type `path` with access `read` or `write`, each through
    /// [`Guard::path`]. Globs, special entries, `globScanMaxDepth`, the legacy `read`/`write` lists and network are
    /// never granted.
    pub fn grants(&self, permissions: &Value) -> Vec<Grant> {
        self.sort(permissions).0
    }

    /// [`Guard::grants`], and the paths it refused with why (each once)
    pub fn sort(&self, permissions: &Value) -> (Vec<Grant>, Vec<Refused>) {
        let (mut out, mut refused): (Vec<Grant>, Vec<Refused>) = (vec![], vec![]);
        for entry in permissions["fileSystem"]["entries"].as_array().into_iter().flatten() {
            let access = match entry["access"].as_str() {
                Some("read") => Access::Read,
                Some("write") => Access::Write,
                _ => continue,
            };
            if entry["path"]["type"] != "path" {
                continue;
            }
            let Some(raw) = entry["path"]["path"].as_str() else { continue };
            match self.check_path(raw, access) {
                Ok(grant) if !out.contains(&grant) => out.push(grant),
                Ok(_) => {}
                Err(why) => Refused::add(&mut refused, raw, access, why),
            }
        }
        (out, refused)
    }

    /// The paths of an apply_patch request that [`Guard::path`] refuses for write, with why
    pub fn refused_patch(&self, changes: &Value) -> Vec<Refused> {
        let mut refused = vec![];
        for change in changes.as_array().into_iter().flatten() {
            for raw in [&change["path"], &change["kind"]["move_path"]].into_iter().filter_map(Value::as_str) {
                if let Err(why) = self.check_path(raw, Access::Write) {
                    Refused::add(&mut refused, raw, Access::Write, why);
                }
            }
        }
        refused
    }

    /// The paths of an apply_patch request, all through [`Guard::path`] for write: each `changes[].path` of the
    /// matching `fileChange` item and, for an update that moves the file, its `kind.move_path` (Security #75: the
    /// target is written too, and the card shows it). `None` when any fails or a change is not shaped as Codex
    /// 0.169.0 sends it (then the request is declined). `grantRoot` is never used.
    pub fn patch(&self, changes: &Value) -> Option<Vec<PathBuf>> {
        let changes = changes.as_array().filter(|c| !c.is_empty())?;
        let mut out: Vec<PathBuf> = vec![];
        let mut add = |raw: &Value| -> Option<()> {
            let path = self.path(raw.as_str()?, Access::Write)?.path;
            if !out.contains(&path) {
                out.push(path);
            }
            Some(())
        };
        for change in changes {
            add(&change["path"])?;
            let kind = &change["kind"];
            match kind["type"].as_str()? {
                "add" | "delete" => {}
                "update" => match &kind["move_path"] {
                    Value::Null => {}
                    target => add(target)?,
                },
                _ => return None,
            }
        }
        Some(out)
    }

    /// True when every path still passes [`Guard::path`] for write as the same real path (an answer to a card)
    pub fn still_writable(&self, paths: &[PathBuf]) -> bool {
        paths.iter().all(|p| self.path(&p.to_string_lossy(), Access::Write).is_some_and(|g| g.path == *p))
    }
}

/// The answer to a scoped permission request: exactly `grants`, for this turn only (an empty list grants nothing)
pub fn grant_answer(grants: &[Grant]) -> Value {
    if grants.is_empty() {
        return json!({ "permissions": {}, "scope": "turn" });
    }
    let paths = |a: Access| grants.iter().filter(|g| g.access == a).map(|g| json!(g.path)).collect::<Vec<_>>();
    let mut fs = json!({
        "entries": grants.iter().map(|g| json!({ "path": { "type": "path", "path": g.path }, "access": g.access })).collect::<Vec<_>>(),
    });
    for (key, access) in [("read", Access::Read), ("write", Access::Write)] {
        let list = paths(access);
        if !list.is_empty() {
            fs[key] = json!(list);
        }
    }
    json!({ "permissions": { "fileSystem": fs }, "scope": "turn" })
}

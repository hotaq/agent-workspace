//! The app's own settings: one small JSON file, `<app data>/settings.json` (0600), like Claude Code's `settings.json`.
//! - What the user chose and the app should remember; no secrets, no chats (those have their own stores).
//! - `{ "version": 1, "sidebarOpen": false }`: a key that is missing or of the wrong type means its default, so a
//!   hand-edited or older file never stops the app. Keys this version does not know are kept when it writes.
//! - A file that is not a plain file of ours (a link, a folder, over 64 KiB, not JSON) is read as "no settings"; the next
//!   write puts a fresh file over it and keeps what was there as `settings.json.bak`.
//! - Writes are atomic (a 0600 temp file, then rename) and no app ever reads half a file.
//!
//! Commands: `settings_get` → `{ sidebarOpen }`; `settings_set { sidebarOpen? }` → the same view.
use crate::chat::ErrorPayload;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const VERSION: u64 = 1;
const MAX_BYTES: u64 = 64 * 1024;

pub struct Settings {
    file: PathBuf,
    lock: Mutex<()>,
}

/// What the screen reads: every setting, its default when the file has none
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// The chat list is beside the chat (wide windows). Default: open
    pub sidebar_open: bool,
}

/// What the screen may change: only what it sends
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Patch {
    pub sidebar_open: Option<bool>,
}

impl Settings {
    pub fn at(app_data: &std::path::Path) -> Self {
        Self { file: app_data.join("settings.json"), lock: Mutex::new(()) }
    }

    /// The file's keys; none when it is missing or not a plain, small JSON object of this user's
    fn read(&self) -> Map<String, Value> {
        self.try_read().unwrap_or_default()
    }

    /// [`Self::read`], but `None` (not an empty list) when the file is missing or not usable
    fn try_read(&self) -> Option<Map<String, Value>> {
        let open = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&self.file);
        let mut f = open.ok()?;
        let meta = f.metadata().ok()?;
        if !meta.is_file() || meta.len() > MAX_BYTES || meta.uid() != crate::codex::user_id() {
            return None;
        }
        let mut text = String::new();
        std::io::Read::by_ref(&mut f).take(MAX_BYTES).read_to_string(&mut text).ok()?;
        match serde_json::from_str(&text) {
            Ok(Value::Object(m)) => Some(m),
            _ => None,
        }
    }

    /// S27: the names in `mcpServers`, only when the file was read as it is (none for a missing or unusable file, so a file that
    /// cannot be read never reads as "no servers" to whoever removes what no entry uses)
    pub fn mcp_names(&self) -> Option<Vec<String>> {
        let _hold = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let m = self.try_read()?;
        match m.get("mcpServers") {
            None => Some(Vec::new()),
            Some(Value::Object(o)) => Some(o.keys().cloned().collect()),
            Some(_) => None,
        }
    }

    /// S27: changes the `mcpServers` object (an empty one when the file has none) with `change`, then writes the file; all of it
    /// under the one lock, so no other write comes between the read and the write. When `change` says no, or the list is
    /// not an object (a hand edit this must not wipe), nothing is written. Only the owner's own commands call it.
    pub fn mcp_edit<T>(&self, change: impl FnOnce(&mut Map<String, Value>) -> Result<T, &'static str>) -> Result<T, &'static str> {
        let _hold = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = self.read();
        let mut list = match m.remove("mcpServers") {
            None => Map::new(),
            Some(Value::Object(o)) => o,
            Some(_) => return Err("the list is not an object"),
        };
        let done = change(&mut list)?;
        m.insert("mcpServers".into(), Value::Object(list));
        m.insert("version".into(), json!(VERSION));
        self.write(&m).map_err(|_| "the settings could not be written")?;
        Ok(done)
    }

    /// S27: the `mcpServers` value of the file, for the Claude folder chat's server runner only. Read only: the screen never
    /// gets it (`View` has no field for it), `Patch` cannot write it, and what `settings_set` writes keeps it as it was.
    /// It holds names, commands and the names of variables (never a value); `Null` when there is none.
    pub fn mcp_servers(&self) -> Value {
        let _hold = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.read().remove("mcpServers").unwrap_or(Value::Null)
    }

    fn view_of(m: &Map<String, Value>) -> View {
        View { sidebar_open: m.get("sidebarOpen").and_then(Value::as_bool).unwrap_or(true) }
    }

    pub fn get(&self) -> View {
        let _hold = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        Self::view_of(&self.read())
    }

    pub fn set(&self, patch: Patch) -> std::io::Result<View> {
        let _hold = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = self.read();
        if let Some(open) = patch.sidebar_open {
            m.insert("sidebarOpen".into(), json!(open));
        }
        m.insert("version".into(), json!(VERSION));
        self.write(&m)?;
        Ok(Self::view_of(&m))
    }

    fn write(&self, m: &Map<String, Value>) -> std::io::Result<()> {
        let dir = self.file.parent().ok_or_else(|| std::io::Error::other("no folder"))?;
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("settings.json.tmp");
        let _ = std::fs::remove_file(&tmp); // a link or a leftover: removed itself, never followed
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&tmp)?;
        let body = serde_json::to_string_pretty(&Value::Object(m.clone())).map_err(std::io::Error::other)?;
        let done = f.write_all(body.as_bytes()).and_then(|_| f.write_all(b"\n")).and_then(|_| f.sync_all()).and_then(|_| {
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
            // what is there now (a plain file only) becomes `.bak`: a rename replaces a link at `.bak` itself, it never
            // follows it (a copy would write through the link to its target)
            if std::fs::symlink_metadata(&self.file).map(|s| s.is_file()).unwrap_or(false) {
                let bak = dir.join("settings.json.bak");
                if std::fs::rename(&self.file, &bak).is_ok() {
                    let _ = std::fs::set_permissions(&bak, std::fs::Permissions::from_mode(0o600));
                }
            }
            std::fs::rename(&tmp, &self.file)
        });
        if done.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        done
    }
}

#[tauri::command]
pub fn settings_get(state: tauri::State<'_, Arc<Settings>>) -> View {
    state.get()
}

#[tauri::command]
pub fn settings_set(state: tauri::State<'_, Arc<Settings>>, patch: Patch) -> Result<View, ErrorPayload> {
    state.set(patch).map_err(|_| ErrorPayload {
        kind: "settings_unavailable",
        message: "settings could not be saved".into(),
        turn: None,
        chat: None,
        path: None,
        why: None,
        note: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("thoth-settings-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn open(v: Option<bool>) -> Patch {
        Patch { sidebar_open: v }
    }

    #[test]
    fn no_file_means_the_defaults_and_set_writes_a_private_file() {
        let d = Dir::new("a");
        let s = Settings::at(&d.0);
        assert_eq!(s.get(), View { sidebar_open: true });
        assert_eq!(s.set(open(Some(false))).unwrap(), View { sidebar_open: false });
        assert_eq!(Settings::at(&d.0).get(), View { sidebar_open: false }, "a new run reads it back");
        let f = d.0.join("settings.json");
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v, json!({ "version": 1, "sidebarOpen": false }));
        assert!(!d.0.join("settings.json.tmp").exists());
    }

    #[test]
    fn an_empty_patch_changes_nothing_and_unknown_keys_survive_a_write() {
        let d = Dir::new("b");
        std::fs::write(d.0.join("settings.json"), r#"{"version":1,"later":{"x":1},"sidebarOpen":false}"#).unwrap();
        let s = Settings::at(&d.0);
        assert_eq!(s.set(open(None)).unwrap(), View { sidebar_open: false });
        let v: Value = serde_json::from_str(&std::fs::read_to_string(d.0.join("settings.json")).unwrap()).unwrap();
        assert_eq!(v["later"], json!({ "x": 1 }));
    }

    #[test]
    fn a_wrong_type_or_a_broken_file_is_the_default_and_the_next_write_keeps_the_old_one_as_bak() {
        let d = Dir::new("c");
        let f = d.0.join("settings.json");
        std::fs::write(&f, r#"{"sidebarOpen":"no"}"#).unwrap();
        let s = Settings::at(&d.0);
        assert_eq!(s.get(), View { sidebar_open: true });
        std::fs::write(&f, "{ not json").unwrap();
        assert_eq!(s.get(), View { sidebar_open: true });
        s.set(open(Some(false))).unwrap();
        assert_eq!(std::fs::read_to_string(d.0.join("settings.json.bak")).unwrap(), "{ not json");
        assert_eq!(s.get(), View { sidebar_open: false });
    }

    #[test]
    fn a_linked_or_huge_file_is_not_read_and_a_link_is_replaced_not_followed() {
        let d = Dir::new("d");
        let other = d.0.join("other.json");
        std::fs::write(&other, r#"{"sidebarOpen":false}"#).unwrap();
        std::os::unix::fs::symlink(&other, d.0.join("settings.json")).unwrap();
        let s = Settings::at(&d.0);
        assert_eq!(s.get(), View { sidebar_open: true }, "a link is not read");
        s.set(open(Some(true))).unwrap();
        assert!(std::fs::symlink_metadata(d.0.join("settings.json")).unwrap().is_file(), "the link is gone, a plain file is there");
        assert_eq!(std::fs::read_to_string(&other).unwrap(), r#"{"sidebarOpen":false}"#, "what it pointed to is untouched");
        std::fs::write(d.0.join("settings.json"), vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert_eq!(s.get(), View { sidebar_open: true });
    }

    #[test]
    fn a_link_in_the_temp_place_is_not_followed() {
        let d = Dir::new("e");
        let victim = d.0.join("victim.txt");
        std::fs::write(&victim, "keep").unwrap();
        std::os::unix::fs::symlink(&victim, d.0.join("settings.json.tmp")).unwrap();
        Settings::at(&d.0).set(open(Some(false))).unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
    }

    #[test]
    fn a_link_at_bak_is_replaced_not_followed_and_bak_is_a_private_plain_file() {
        let d = Dir::new("f");
        let s = Settings::at(&d.0);
        s.set(open(Some(false))).unwrap();
        let victim = d.0.join("victim.txt");
        std::fs::write(&victim, "keep").unwrap();
        std::os::unix::fs::symlink(&victim, d.0.join("settings.json.bak")).unwrap();
        s.set(open(Some(true))).unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep", "what the link pointed to is untouched");
        let bak = std::fs::symlink_metadata(d.0.join("settings.json.bak")).unwrap();
        assert!(bak.is_file() && bak.permissions().mode() & 0o777 == 0o600, "a plain 0600 file, not a link");
        assert_eq!(std::fs::read_to_string(d.0.join("settings.json.bak")).unwrap().contains("false"), true, "it holds the old settings");
        assert_eq!(s.get(), View { sidebar_open: true });
    }

    #[test]
    fn the_patch_takes_only_the_keys_it_knows() {
        assert!(serde_json::from_str::<Patch>(r#"{"sidebarOpen":true}"#).is_ok());
        assert!(serde_json::from_str::<Patch>(r#"{"sidebarOpen":1}"#).is_err());
        assert!(serde_json::from_str::<Patch>(r#"{"other":true}"#).is_err());
    }
    /// S27 G2: the server list is read by Rust only: the screen's reply has no trace of it, the patch cannot write it, and a
    /// write of another setting leaves it as it was
    #[test]
    fn the_mcp_server_list_is_read_only_and_never_in_the_view() {
        let d = Dir::new("g");
        let list = json!({"demo": {"command": "/usr/bin/perl", "args": ["-e", "1"], "env": ["DEMO_TOKEN"]}});
        std::fs::write(d.0.join("settings.json"), json!({"version": 1, "mcpServers": list}).to_string()).unwrap();
        let s = Settings::at(&d.0);
        assert_eq!(s.mcp_servers(), list);
        let view = serde_json::to_string(&s.get()).unwrap();
        assert_eq!(view, r#"{"sidebarOpen":true}"#);
        assert!(!view.contains("demo") && !view.contains("DEMO_TOKEN") && !view.contains("perl"));
        assert!(serde_json::from_str::<Patch>(r#"{"mcpServers":{}}"#).is_err());
        let set = serde_json::to_string(&s.set(open(Some(false))).unwrap()).unwrap();
        assert_eq!(set, r#"{"sidebarOpen":false}"#);
        assert_eq!(s.mcp_servers(), list, "a write of another setting keeps the list");
        assert_eq!(Settings::at(&d.0.join("nowhere")).mcp_servers(), Value::Null);
    }

    /// S27 PR 2: Rust's one writer of the list keeps everything else of the file, writes nothing when the change says no, and never
    /// wipes a list that is not an object
    #[test]
    fn the_mcp_list_is_changed_under_the_lock_and_the_rest_of_the_file_stays() {
        let d = Dir::new("h");
        std::fs::write(d.0.join("settings.json"), json!({"version": 1, "sidebarOpen": false, "other": [1], "mcpServers": {"a": {"command": "/x"}}}).to_string()).unwrap();
        let s = Settings::at(&d.0);
        assert_eq!(s.mcp_names(), Some(vec!["a".to_owned()]));
        let before = std::fs::read_to_string(d.0.join("settings.json")).unwrap();
        assert_eq!(s.mcp_edit(|l| { l.insert("b".into(), json!({"command": "/y"})); Err::<(), _>("no") }), Err("no"));
        assert_eq!(std::fs::read_to_string(d.0.join("settings.json")).unwrap(), before, "a refused change writes nothing");
        assert_eq!(s.mcp_edit(|l| { l.insert("b".into(), json!({"command": "/y"})); Ok(l.len()) }), Ok(2));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(d.0.join("settings.json")).unwrap()).unwrap();
        assert_eq!((v["sidebarOpen"].clone(), v["other"].clone()), (json!(false), json!([1])));
        assert_eq!(v["mcpServers"].as_object().unwrap().len(), 2);
        assert_eq!(std::fs::read_to_string(d.0.join("settings.json.bak")).unwrap(), before, "the file before is kept");
        assert_eq!(std::fs::metadata(d.0.join("settings.json")).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(!s.get().sidebar_open);
        // a list that is not an object is not replaced; a file that cannot be read has no names (not "no servers")
        std::fs::write(d.0.join("settings.json"), r#"{"mcpServers": []}"#).unwrap();
        assert_eq!(s.mcp_edit(|_| Ok(())), Err("the list is not an object"));
        assert_eq!(s.mcp_names(), None);
        std::fs::write(d.0.join("settings.json"), "nope").unwrap();
        assert_eq!(s.mcp_names(), None);
        std::fs::remove_file(d.0.join("settings.json")).unwrap();
        assert_eq!(s.mcp_names(), None);
        assert_eq!(s.mcp_edit(|l| { l.insert("c".into(), json!({})); Ok(()) }), Ok(()), "a missing file starts a list");
        assert_eq!(s.mcp_names(), Some(vec!["c".to_owned()]));
    }
}

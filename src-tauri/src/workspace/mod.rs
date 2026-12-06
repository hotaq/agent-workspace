//! S10: Codex works in a folder the owner picked (the engine, PR 2a; docs/stories/S10-work-folder.md).
//!
//! Each folder chat gets its own `codex app-server` (never the text-only one), started from a private empty folder
//! with only the core environment variables, and with Codex's own barrier on (Security rules 1, 7 and 9):
//! - the filesystem permission profile `aw_folder`: writes only in the chat's folder, the secret folders and `.env`
//!   files denied, no network
//! - approval policy `granular`: Codex itself rejects every request to run outside the sandbox and keeps only scoped
//!   permission requests and MCP tool prompts
//! - only `request_permissions_tool` turned on among the permission features; the rest of block 6 and more off
//!
//! Every setting is read back (`config/read` from the private folder, then from the chat's folder) and every thread
//! reply is checked; anything else stops the chat before a turn (fail closed). Until PR 2b forwards approvals, every
//! request is declined and every scoped permission request gets nothing ([`crate::codex`]'s `decline`).
//!
//! Also here: [`Guard`] (rule 8, the path filter every grant goes through), [`Activity`] (what a turn did, as plain
//! text), [`kill_command_groups`] (Stop ends a running command) and [`FolderRecord`] (which folder chats are the app's).

pub mod approvals;
pub mod folder;

use crate::codex::{history_of, initialize_params, valid_id, CodexError, Conversation, HistoryTurn, Proc, StartHandle, Turns, WorkDir};
use crate::workspace::folder::{check_folder, FolderRefusal};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The permission profile every folder chat runs with
pub const PROFILE: &str = "aw_folder";

/// Features turned off in a folder process (`config/read` must report each `false`): the text-only list without
/// `shell_tool` and `code_mode_host` (commands, apply_patch and MCP need them), every block-6 feature of 0.169.0 except
/// `request_permissions_tool` (rule 7), and `goals`, `skill_search`, `workspace_dependencies`, `sleep_tool` (rule 9).
pub const FEATURES_OFF: [&str; 53] = [
    // the app's text-only list (codex.rs) minus shell_tool and code_mode_host
    "hooks", "unified_exec", "shell_snapshot", "browser_use", "browser_use_external", "computer_use", "in_app_browser",
    "image_generation", "plugins", "remote_plugin", "apps", "tool_suggest", "memories",
    // block 6 (rule 6) as named by Codex 0.169.0's experimentalFeature/list
    "agent_message_board", "agent_message_board_mcp", "auth_elicitation", "code_mode", "code_mode_buffered_exec",
    "code_mode_host_grpc", "code_mode_host_output_truncation", "code_mode_interrupt", "code_mode_only",
    "code_mode_only_strict_3p_tools", "code_mode_prewarm", "code_mode_tool_description_first", "code_mode_tool_search",
    "daemon_auto_start", "enable_fanout", "enable_mcp_apps", "exec_permission_approvals", "external_agent_memory_import",
    "guardian_approval", "js_repl", "js_repl_tools_only", "multi_agent", "multi_agent_mode", "multi_agent_v2",
    "multi_agent_v2_dynamic_tools", "network_proxy", "realtime_conversation", "remote_control", "request_rule",
    "respect_system_proxy", "shell_snapshot_v2", "shell_zsh_fork", "skill_mcp_dependency_install",
    "system_proxy_fallback", "unified_exec_zsh_fork", "worktrees",
    // rule 9
    "goals", "skill_search", "workspace_dependencies", "sleep_tool",
];

/// The one permission feature turned on (rule 7); `config/read` must report it `true`
pub const FEATURE_ON: &str = "request_permissions_tool";

/// Denied in the profile and never granted, under the account's home folder (rules 1 and 9)
pub const HOME_DENY: [&str; 18] = [
    ".ssh", ".codex", ".aws", ".gnupg", ".kube", ".config", "Library", ".docker", ".npmrc", ".netrc", ".pypirc",
    ".git-credentials", ".claude", ".gemini", ".agents", ".password-store", ".1password", ".local",
];

/// Environment variables a folder process keeps (everything else is dropped); MCP servers add the names they declare
const CORE_ENV: [&str; 10] = ["HOME", "USER", "LOGNAME", "PATH", "SHELL", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "CODEX_HOME"];

/// Told to Codex at `thread/start` (it survives `thread/resume`, which cannot replace it: S10 probe 8)
const INSTRUCTIONS: &str = "Commands run in a sandbox: writes only inside the working folder, no network. Never ask to \
run a command outside the sandbox (that is always declined). When you need more, ask with the permission request tool \
for exactly the files you need (read or write); network is never granted.";

/// The approval policy of every folder chat (rule 7)
pub fn granular() -> Value {
    json!({ "granular": { "sandbox_approval": false, "rules": false, "skill_approval": false, "request_permissions": true, "mcp_elicitations": true } })
}

/// A TOML basic string (quotes, backslashes and control characters escaped)
fn toml_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The `-c` value of the profile: `:workspace` (the chat's folder writable), temp folders read-only, `deny` denied,
/// `.env` files denied anywhere in the folder, no network. No `glob_scan_max_depth`: the default reaches deeper
/// (Security, #68).
/// The workspace part of the profile: the chat's folder writable, `.env` files in it denied
const WORKSPACE_ROOTS: &str = r#"{"."="write", "**/*.env"="deny", "**/*.env.*"="deny"}"#;

/// The profile's `filesystem` table as `config/read` must report it (the same entries as [`profile_toml`])
fn profile_filesystem(deny: &[PathBuf]) -> serde_json::Map<String, Value> {
    let mut fs = serde_json::Map::new();
    fs.insert(":tmpdir".into(), json!("read"));
    fs.insert(":slash_tmp".into(), json!("read"));
    for d in deny {
        fs.insert(d.to_string_lossy().into_owned(), json!("deny"));
    }
    fs.insert(":workspace_roots".into(), json!({ ".": "write", "**/*.env": "deny", "**/*.env.*": "deny" }));
    fs
}

fn profile_toml(deny: &[PathBuf]) -> String {
    let mut fs = vec![r#"":tmpdir"="read""#.to_owned(), r#"":slash_tmp"="read""#.to_owned()];
    fs.extend(deny.iter().map(|p| format!("{}=\"deny\"", toml_str(&p.to_string_lossy()))));
    fs.push(format!("\":workspace_roots\"={WORKSPACE_ROOTS}"));
    format!("permissions={{{PROFILE}={{extends=\":workspace\", filesystem={{{}}}, network={{enabled=false}}}}}}", fs.join(", "))
}

/// Command line of a folder process. `mcp`: the user's MCP servers and their configured tools, each forced to ask
/// before every tool call (rule 5; a tool's own `approval_mode` wins over its server's default in Codex 0.169.0).
fn folder_args(deny: &[PathBuf], mcp: &Mcp) -> Vec<String> {
    let mut args: Vec<String> = ["app-server", "--listen", "stdio://"].map(String::from).to_vec();
    for feature in FEATURES_OFF {
        args.extend(["--disable".into(), feature.into()]);
    }
    let mut settings: Vec<String> = [
        "approval_policy={granular={sandbox_approval=false, rules=false, skill_approval=false, request_permissions=true, mcp_elicitations=true}}",
        "approvals_reviewer=\"user\"", "web_search=\"cached\"", "project_doc_max_bytes=0", "allow_symlinked_codex_home=false",
        "shell_environment_policy.inherit=\"core\"", "sandbox_workspace_write.network_access=false",
        "sandbox_workspace_write.writable_roots=[]", "sandbox_workspace_write.exclude_slash_tmp=true",
        "sandbox_workspace_write.exclude_tmpdir_env_var=true", "notify=[]", "hooks={}", "allow_login_shell=false",
        "history.persistence=\"none\"", "check_for_update_on_startup=false",
    ]
    .map(String::from)
    .to_vec();
    settings.push(format!("features.{FEATURE_ON}=true"));
    settings.push(format!("default_permissions=\"{PROFILE}\""));
    settings.push(profile_toml(deny));
    settings.extend(mcp.names.iter().map(|name| format!("mcp_servers.{name}.default_tools_approval_mode=\"prompt\"")));
    settings.extend(mcp.tools.iter().map(|(name, tool)| format!("mcp_servers.{name}.tools.{tool}.approval_mode=\"prompt\"")));
    for setting in settings {
        args.extend(["-c".into(), setting]);
    }
    args
}

/// A plain environment variable name (`A-Z a-z 0-9 _`, not starting with a digit)
fn env_name(name: &str) -> bool {
    !name.is_empty() && !name.as_bytes()[0].is_ascii_digit() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The environment of a folder process: [`CORE_ENV`] and the variables the user's MCP servers declare (`env_vars`),
/// each only if set here. `get` reads this process's environment.
fn folder_env(get: impl Fn(&str) -> Option<String>, declared: &[String]) -> Vec<(String, String)> {
    let mut names: Vec<&str> = CORE_ENV.to_vec();
    names.extend(declared.iter().map(String::as_str).filter(|n| env_name(n)));
    let mut seen = HashSet::new();
    names.into_iter().filter(|n| seen.insert(*n)).filter_map(|n| get(n).map(|v| (n.to_owned(), v))).collect()
}

/// The user's MCP servers a folder process sees, their configured tools, and the environment variables they need
#[derive(Debug, Default, PartialEq)]
struct Mcp {
    names: Vec<String>,
    /// `(server, tool)` of every `mcp_servers.<server>.tools.<tool>` table
    tools: Vec<(String, String)>,
    env_vars: Vec<String>,
}

/// A name that can be set from the command line (`-c a.b.c=…` splits on dots)
fn plain_key(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The profile as `config/read` reports it must be exactly ours: a profile already in the user's config would merge
/// its own keys in (more writable folders, network)
fn profile_ok(profile: &Value, deny: &[PathBuf]) -> bool {
    let Some(p) = profile.as_object() else { return false };
    let known = ["description", "extends", "workspace_roots", "filesystem", "network"];
    let Some(mut fs) = p.get("filesystem").and_then(Value::as_object).cloned() else { return false };
    let depth = fs.remove("glob_scan_max_depth");
    let Some(network) = p.get("network").and_then(Value::as_object) else { return false };
    p.keys().all(|k| known.contains(&k.as_str()))
        && p["extends"] == ":workspace"
        && p.get("workspace_roots").is_none_or(Value::is_null)
        && depth.is_none_or(|d| d.is_null())
        && fs == profile_filesystem(deny)
        && network.get("enabled") == Some(&json!(false))
        && network.iter().all(|(k, v)| k == "enabled" || v.is_null())
}

/// Checks a folder process's `config/read` (with `includeLayers`): every forced setting, the profile's contents
/// (`deny`: its deny list), the features, no `sandbox_mode` anywhere (it would switch the profile off), no enabled
/// project layer, and MCP servers only from the user's own config. `forced`: the MCP servers and tools already forced
/// to `prompt` (`None` on the first read, which only collects them).
fn check_folder_config(read: &Value, deny: &[PathBuf], forced: Option<&Mcp>) -> Result<Mcp, CodexError> {
    let config = read["config"].as_object().ok_or(CodexError::Protocol("config/read without a config object"))?;
    let get = |key: &str| config.get(key).unwrap_or(&Value::Null);
    if !get("sandbox_mode").is_null() {
        return Err(CodexError::Unsafe("a Codex config sets sandbox_mode, which turns the folder protection off: remove it to use folder chats"));
    }
    let sww = get("sandbox_workspace_write");
    let no_hooks = get("hooks").as_object().is_some_and(|h| h.values().all(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty)));
    let forced_ok = get("approval_policy") == &granular()
        && get("approvals_reviewer") == "user"
        && get("web_search") == "cached"
        && get("project_doc_max_bytes") == 0
        && get("allow_symlinked_codex_home") == false
        && get("allow_login_shell") == false
        && get("notify") == &json!([])
        && no_hooks
        && get("history")["persistence"] == "none"
        && get("check_for_update_on_startup") == false
        && get("shell_environment_policy")["inherit"] == "core"
        && get("default_permissions") == PROFILE
        && profile_ok(&get("permissions")[PROFILE], deny)
        && sww["network_access"] == false
        && sww["writable_roots"] == json!([])
        && sww["exclude_slash_tmp"] == true
        && sww["exclude_tmpdir_env_var"] == true;
    if !forced_ok {
        return Err(CodexError::Unsafe("Codex did not take the folder chat settings"));
    }
    let features = get("features").as_object().ok_or(CodexError::Protocol("config without features"))?;
    if FEATURES_OFF.iter().any(|f| features.get(*f) != Some(&json!(false))) || features.get(FEATURE_ON) != Some(&json!(true)) {
        return Err(CodexError::Unsafe("a Codex feature could not be set for folder chats"));
    }
    for layer in read["layers"].as_array().ok_or(CodexError::Protocol("config/read without layers"))? {
        if layer["name"]["type"] == "project" && layer["disabledReason"].as_str().is_none_or(str::is_empty) {
            return Err(CodexError::Unsafe("a project's .codex config would apply to this folder"));
        }
    }
    let servers = match get("mcp_servers") {
        Value::Null => return Ok(Mcp::default()),
        Value::Object(servers) => servers,
        _ => return Err(CodexError::Protocol("mcp_servers is not a table")),
    };
    let mut mcp = Mcp::default();
    for (name, server) in servers {
        let server = server.as_object().ok_or(CodexError::Protocol("an MCP server entry is not a table"))?;
        if server.get("enabled") == Some(&json!(false)) {
            continue;
        }
        if !plain_key(name) {
            return Err(CodexError::Unsafe("an MCP server name in the Codex config cannot be set from the command line"));
        }
        let from_user = ["command", "url"].iter().any(|k| read["origins"][format!("mcp_servers.{name}.{k}")]["name"]["type"] == "user");
        if !from_user {
            return Err(CodexError::Unsafe("an MCP server comes from somewhere other than your own Codex config"));
        }
        let tools = match server.get("tools") {
            None | Some(Value::Null) => serde_json::Map::new(),
            Some(Value::Object(tools)) => tools.clone(),
            Some(_) => return Err(CodexError::Protocol("an MCP server's tools is not a table")),
        };
        for (tool, settings) in &tools {
            if !plain_key(tool) {
                return Err(CodexError::Unsafe("an MCP tool name in the Codex config cannot be set from the command line"));
            }
            if forced.is_some() && settings["approval_mode"] != "prompt" {
                return Err(CodexError::Unsafe("an MCP tool would run without asking"));
            }
            mcp.tools.push((name.clone(), tool.clone()));
        }
        if forced.is_some_and(|f| !f.names.contains(name)) || (forced.is_some() && server.get("default_tools_approval_mode") != Some(&json!("prompt"))) {
            return Err(CodexError::Unsafe("an MCP server would run tools without asking"));
        }
        mcp.names.push(name.clone());
        let declared = server.get("env_vars").and_then(Value::as_array).into_iter().flatten();
        mcp.env_vars.extend(declared.filter_map(|v| v.as_str().or_else(|| v["name"].as_str())).map(str::to_owned));
        // an HTTP server's token and header values come from these variables
        mcp.env_vars.extend(server.get("bearer_token_env_var").and_then(Value::as_str).map(str::to_owned));
        let headers = server.get("env_http_headers").and_then(Value::as_object).into_iter().flatten();
        mcp.env_vars.extend(headers.filter_map(|(_, v)| v.as_str()).map(str::to_owned));
    }
    mcp.names.sort();
    mcp.tools.sort();
    if forced.is_some_and(|f| f.tools != mcp.tools) {
        return Err(CodexError::Unsafe("the MCP tools changed while the folder chat started"));
    }
    Ok(mcp)
}

/// Unix seconds → "2026-12-02 10:05" (UTC)
fn utc_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}", rem / 3_600, rem % 3_600 / 60)
}

fn folder_initialize_params() -> Value {
    let mut p = initialize_params();
    p["capabilities"] = json!({ "experimentalApi": true }); // thread replies carry activePermissionProfile only then
    p
}

/// `thread/start` of a folder chat: no `sandbox` (it would switch the profile off), the granular policy, a saved chat.
/// `notes`: the owner's saved notes for this chat (S11), after the S10 rules
fn thread_start_params(folder: &Path, notes: &str) -> Value {
    json!({
        "cwd": folder,
        "approvalPolicy": granular(),
        "approvalsReviewer": "user",
        "ephemeral": false,
        "developerInstructions": crate::memory::instructions(&folder_preamble(), notes),
    })
}

/// What a folder chat is always told first: the time and the S10 rules
pub fn folder_preamble() -> String {
    format!("The current time is {} UTC. {INSTRUCTIONS}\n{}", utc_now(), crate::memory::suggest::INSTRUCTION)
}

/// `thread/resume` of a folder chat: the same settings again, no instructions (they are kept from the start)
fn thread_resume_params(id: &str, folder: &Path) -> Value {
    json!({ "threadId": id, "cwd": folder, "approvalPolicy": granular(), "approvalsReviewer": "user", "excludeTurns": true })
}

/// A folder thread's reply must show our profile, policy, reviewer and folder
fn check_effective(reply: &Value, folder: &Path) -> Result<(), CodexError> {
    let here = reply["cwd"].as_str().and_then(|c| std::fs::canonicalize(c).ok());
    let ok = reply["activePermissionProfile"]["id"] == PROFILE
        && reply["approvalPolicy"] == granular()
        && reply["approvalsReviewer"] == "user"
        && here.is_some()
        && here == std::fs::canonicalize(folder).ok();
    if !ok {
        return Err(CodexError::Unsafe("Codex did not take the folder chat settings for this chat"));
    }
    Ok(())
}

// ---- rule 8: the path filter ----

/// The real path of `path`, also when it does not exist yet: its nearest existing folder's real path (links and
/// firmlinks resolved, such as /var → /private/var), with the rest added
fn real_path(path: &Path) -> PathBuf {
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
fn fold(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).map(|c| if c == 'ſ' { 's' } else { c }).collect()
}

/// Names never granted, anywhere on a path (compared folded): Codex's protected folders, and `.env` files
fn banned_name(name: &str) -> bool {
    let n = fold(name);
    [".git", ".codex", ".agents", ".aws"].contains(&n.as_str()) || n == ".env" || n.ends_with(".env") || n.contains(".env.")
}

/// `path` is `base` or lies under it, compared folded
fn under_folded(path: &Path, base: &Path) -> bool {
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
    fn add(list: &mut Vec<Self>, raw: &str, access: Access, why: &'static str) {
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

type Checker = Box<dyn Fn(&Path) -> Result<PathBuf, FolderRefusal> + Send + Sync>;

/// Security rule 8: no path reaches Codex unless it passes here (a grant beneath a denied path can open it).
pub struct Guard {
    /// `check_folder` (rule 3), giving the folder's real path
    check: Checker,
    /// The profile's deny list, real paths where they exist
    deny: Vec<PathBuf>,
}

impl Guard {
    /// The app's guard: `check_folder` with the app's data and chats folders, and the deny list under the account's home
    pub fn new(app_data: &Path, chats: &Path) -> Result<Self, CodexError> {
        let home = crate::workspace::folder::account_home(crate::codex::user_id()).ok_or(CodexError::Unsafe("the home folder could not be found"))?;
        let (data, chat_dir) = (app_data.to_owned(), chats.to_owned());
        let check: Checker = Box::new(move |p| check_folder(p, &data, &chat_dir).map(|f| f.as_path().to_owned()));
        Ok(Self::with(check, &home, app_data))
    }

    fn with(check: Checker, home: &Path, app_data: &Path) -> Self {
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

// ---- activity ----

/// Longest text of one activity field we pass on (bytes); longer text ends with "…"
pub const MAX_ACTIVITY_TEXT: usize = 64 * 1024;

/// One thing a folder chat's turn did, for the screen: plain text only (escape sequences and control characters
/// removed, long text cut)
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Activity {
    /// Codex's item id (the turn id for a diff)
    pub item: String,
    /// `command`, `fileChange`, `webSearch`, `mcpToolCall` or `diff`
    pub kind: &'static str,
    /// `started`, `output` (a piece of command output), `completed` or `updated` (the turn's diff)
    pub phase: &'static str,
    /// Codex's status (`inProgress`, `completed`, `failed`, `declined`), when it gives one
    pub status: Option<String>,
    pub detail: Value,
}

/// `text` without terminal escape sequences (CSI, OSC and other ESC sequences), control characters other than
/// newline and tab, or bidirectional controls, cut at [`MAX_ACTIVITY_TEXT`]
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(MAX_ACTIVITY_TEXT));
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    // CSI: parameters and intermediates, then one final byte @..~
                    while let Some(&n) = chars.peek() {
                        chars.next();
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | '_' | '^') => {
                    // OSC / DCS / APC / PM: up to BEL or ST (ESC \)
                    while let Some(n) = chars.next() {
                        if n == '\u{7}' || (n == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\u{9b}' => {
                for n in chars.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            '\n' | '\t' => out.push(c),
            // bidirectional overrides, embeddings, isolates and marks: they can make text read in another order
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
        if out.len() >= MAX_ACTIVITY_TEXT {
            let mut cut = MAX_ACTIVITY_TEXT;
            while !out.is_char_boundary(cut) {
                cut -= 1;
            }
            out.truncate(cut);
            out.push('…');
            break;
        }
    }
    out
}

/// [`plain`] of the end of `text`, and whether it was cut: a long command output keeps its last
/// [`MAX_ACTIVITY_TEXT`] (from a line start when one is near). The flag says so, not a mark in the text, as an output
/// may start with "…" itself (Tester #76: the end of an output is what you read)
pub fn plain_tail(text: &str) -> (String, bool) {
    if text.len() <= MAX_ACTIVITY_TEXT {
        return (plain(text), false);
    }
    let mut at = text.len() - MAX_ACTIVITY_TEXT + 1;
    while !text.is_char_boundary(at) {
        at += 1;
    }
    let tail = &text[at..];
    let tail = tail.find('\n').filter(|&n| n < 4096).map_or(tail, |n| &tail[n + 1..]);
    (plain(tail), true)
}

fn text_of(v: &Value) -> Value {
    v.as_str().map_or(Value::Null, |s| json!(plain(s)))
}

impl Activity {
    /// The activity in one notification [`Conversation::run_with`] passed on, or `None`
    pub fn read(msg: &Value) -> Option<Self> {
        let p = &msg["params"];
        let method = msg["method"].as_str()?;
        if method == "item/commandExecution/outputDelta" {
            return Some(Self { item: p["itemId"].as_str()?.into(), kind: "command", phase: "output", status: None, detail: json!({ "delta": text_of(&p["delta"]) }) });
        }
        if method == "turn/diff/updated" {
            return Some(Self { item: p["turnId"].as_str()?.into(), kind: "diff", phase: "updated", status: None, detail: json!({ "diff": text_of(&p["diff"]) }) });
        }
        let phase = match method {
            "item/started" => "started",
            "item/completed" => "completed",
            _ => return None,
        };
        let it = &p["item"];
        let (kind, detail) = match it["type"].as_str()? {
            "commandExecution" => {
                // `outputCut`: `output` is only the end of it (the screen joins it to the pieces it streamed)
                let (output, cut) = it["aggregatedOutput"].as_str().map_or((Value::Null, false), |s| {
                    let (tail, cut) = plain_tail(s);
                    (json!(tail), cut)
                });
                ("command", json!({ "command": text_of(&it["command"]), "cwd": text_of(&it["cwd"]), "exitCode": it["exitCode"], "durationMs": it["durationMs"], "output": output, "outputCut": cut }))
            }
            "fileChange" => {
                let changes: Vec<Value> = it["changes"].as_array().into_iter().flatten()
                    .map(|c| json!({ "path": text_of(&c["path"]), "kind": c["kind"]["type"].as_str().map(plain), "diff": text_of(&c["diff"]) }))
                    .collect();
                ("fileChange", json!({ "changes": changes }))
            }
            "webSearch" => {
                // `results` comes only from a standalone search (Codex 0.169.0 schema: optional, often null); the
                // `action` says what was done: search, openPage or findInPage (with its URL)
                let results = it["results"].as_array().map(|all| {
                    all.iter().map(|r| json!({ "title": text_of(&r["title"]), "url": text_of(&r["url"]) })).collect::<Vec<Value>>()
                });
                let a = &it["action"];
                let action = if a.is_object() { json!({ "type": text_of(&a["type"]), "url": text_of(&a["url"]), "pattern": text_of(&a["pattern"]) }) } else { Value::Null };
                ("webSearch", json!({ "query": text_of(&it["query"]), "results": results, "action": action }))
            }
            "mcpToolCall" => {
                let result: Vec<Value> = it["result"]["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "text").map(|c| text_of(&c["text"])).collect();
                let arguments = if it["arguments"].is_null() { Value::Null } else { json!(plain(&it["arguments"].to_string())) };
                ("mcpToolCall", json!({ "server": text_of(&it["server"]), "tool": text_of(&it["tool"]), "arguments": arguments, "result": result, "error": text_of(&it["error"]["message"]) }))
            }
            _ => return None,
        };
        Some(Self { item: it["id"].as_str()?.into(), kind, phase, status: it["status"].as_str().map(plain), detail })
    }
}

// ---- Stop: a running command's process group ----

/// The process groups of the commands a folder process `parent` runs now: each of its children that leads its own
/// process group and runs in Codex's sandbox, or is still `sandbox-exec` entering it (a command that has just
/// started). MCP servers and helpers run outside the sandbox, so they are left alone. Codex goes on running a command
/// after `turn/interrupt` and after Codex itself is killed (S10 probe 6), so Stop, release and quit end these.
pub fn command_groups(parent: u32) -> Vec<libc::pid_t> {
    children(parent)
        .into_iter()
        // SAFETY: getpgid reads the process table only.
        .filter(|&pid| unsafe { libc::getpgid(pid) } == pid && (sandboxed(pid) || is_sandbox_exec(pid)))
        .collect()
}

/// SIGTERM to each whole group, then SIGKILL after 1 s to any still there
pub fn end_groups(groups: &[libc::pid_t]) {
    term_groups(groups);
    finish_groups(groups);
}

/// True when `group` may get a signal to the whole group now: never 0, 1 or below (that would reach the app's own
/// group, launchd or every process), and only while all its live members are sandboxed (Lead/Security #75: checked
/// right before each signal, also after the 1 s wait)
fn may_signal(group: libc::pid_t) -> bool {
    group > 1 && sandboxed_group(group)
}

/// SIGTERM to each whole group that still [`may_signal`]
pub fn term_groups(groups: &[libc::pid_t]) {
    for &group in groups {
        if may_signal(group) {
            // SAFETY: a signal to a sandboxed process group of ours (checked just above); no memory is touched.
            unsafe { libc::kill(-group, libc::SIGTERM) };
        }
    }
}

/// After [`term_groups`]: SIGKILL to any group still there after 1 s
pub fn finish_groups(groups: &[libc::pid_t]) {
    if groups.is_empty() {
        return;
    }
    // SAFETY: signal 0 only checks that the group still exists.
    let alive = |g: libc::pid_t| g > 1 && unsafe { libc::kill(-g, 0) } == 0;
    let until = Instant::now() + Duration::from_secs(1);
    while groups.iter().any(|&g| alive(g)) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    for &group in groups.iter().filter(|&&g| g > 1 && alive(g)) {
        if may_signal(group) {
            // SAFETY: as in `term_groups`, checked again after the wait.
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
    }
}

/// Ends the commands a folder process `parent` runs now ([`command_groups`], then [`end_groups`])
pub fn kill_command_groups(parent: u32) {
    end_groups(&command_groups(parent));
}

/// True while process group `group` has live members and every one of them runs in a sandbox (or is entering it): a
/// command group seen earlier whose leader may have exited (a group id is only reused once the group is empty, and
/// an unrelated group would not be sandboxed). Checked again right before every signal to a whole group.
pub fn sandboxed_group(group: libc::pid_t) -> bool {
    let members: Vec<libc::pid_t> = group_members(group).into_iter().filter(|&p| !zombie(p)).collect();
    !members.is_empty() && members.iter().all(|&p| sandboxed(p) || is_sandbox_exec(p))
}

/// Every process folder process `parent` starts goes into `seen`, until `gone` (Lead's ruling on #72: each
/// command's group is known from its start, also when its leader exits first). A command's group id is its first
/// process's id, a child of `parent`, so `seen` also says which groups are this chat's and no other's (Tester #75).
/// macOS: a kqueue fork notice wakes this at once (posix_spawn and fork both send it) and the children are listed
/// then, before a command's `sandbox-exec` (about 4 ms) is over; it also looks every 100 ms. Entries whose process
/// and group are both gone are dropped every second.
#[cfg(target_os = "macos")]
pub fn track_children(parent: u32, seen: &Mutex<HashSet<libc::pid_t>>, gone: &std::sync::atomic::AtomicBool) {
    use std::sync::atomic::Ordering::SeqCst;
    let Ok(pid) = libc::pid_t::try_from(parent) else { return };
    if pid <= 0 {
        return;
    }
    // SAFETY: kqueue takes no arguments; the descriptor is closed below.
    let kq = unsafe { libc::kqueue() };
    if kq >= 0 {
        // SAFETY: a plain C struct of integers and a pointer: all zeros is a valid value.
        let mut watch: libc::kevent = unsafe { std::mem::zeroed() };
        watch.ident = pid as usize;
        watch.filter = libc::EVFILT_PROC;
        watch.flags = libc::EV_ADD | libc::EV_CLEAR;
        watch.fflags = libc::NOTE_FORK | libc::NOTE_EXIT;
        // SAFETY: one change in, no events out.
        unsafe { libc::kevent(kq, &watch, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
    }
    let mut pruned = Instant::now();
    while !gone.load(SeqCst) {
        let mut exited = false;
        if kq >= 0 {
            // SAFETY: as above.
            let mut events: [libc::kevent; 8] = unsafe { std::mem::zeroed() };
            let wait = libc::timespec { tv_sec: 0, tv_nsec: 100_000_000 };
            // SAFETY: no changes in, at most 8 events out into `events`.
            let n = unsafe { libc::kevent(kq, std::ptr::null(), 0, events.as_mut_ptr(), 8, &wait) };
            exited = events[..usize::try_from(n).unwrap_or(0)].iter().any(|e| e.fflags & libc::NOTE_EXIT != 0);
        } else {
            std::thread::sleep(Duration::from_millis(20));
        }
        let found = children(parent);
        let mut seen = seen.lock().unwrap();
        seen.extend(found);
        if pruned.elapsed() >= Duration::from_secs(1) {
            // SAFETY: signal 0 only checks that the process exists.
            seen.retain(|&p| unsafe { libc::kill(p, 0) } == 0 || !group_members(p).is_empty());
            pruned = Instant::now();
        }
        drop(seen);
        if exited {
            break;
        }
    }
    if kq >= 0 {
        // SAFETY: our own descriptor, closed once.
        unsafe { libc::close(kq) };
    }
}

/// The direct children of `parent` (macOS `proc_listchildpids`)
#[cfg(target_os = "macos")]
fn children(parent: u32) -> Vec<libc::pid_t> {
    // 0 would list the kernel's children; never ours
    let parent = match libc::pid_t::try_from(parent) {
        Ok(p) if p > 0 => p,
        _ => return vec![],
    };
    let mut pids = vec![0 as libc::pid_t; 4096];
    let bytes = libc::c_int::try_from(pids.len() * std::mem::size_of::<libc::pid_t>()).unwrap_or(0);
    // SAFETY: the buffer holds `bytes` bytes; the call writes at most that many.
    let n = unsafe { libc::proc_listchildpids(parent, pids.as_mut_ptr().cast(), bytes) };
    if n <= 0 {
        return vec![];
    }
    // the count of pids on current macOS (some versions give bytes): unused slots stay 0 either way
    pids.truncate((n as usize).min(pids.len()));
    pids.retain(|&p| p > 0);
    pids
}

/// The members of process group `group` (macOS `proc_listpgrppids`)
#[cfg(target_os = "macos")]
fn group_members(group: libc::pid_t) -> Vec<libc::pid_t> {
    if group <= 1 {
        return vec![];
    }
    let mut pids = vec![0 as libc::pid_t; 4096];
    let bytes = libc::c_int::try_from(pids.len() * std::mem::size_of::<libc::pid_t>()).unwrap_or(0);
    // SAFETY: the buffer holds `bytes` bytes; the call writes at most that many.
    let n = unsafe { libc::proc_listpgrppids(group, pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(usize::try_from(n).unwrap_or(0).min(pids.len()));
    pids.retain(|&p| p > 0);
    pids
}

/// Process `pid`'s owner, parent, group and state (macOS `proc_pidinfo`, `PROC_PIDTBSDINFO`)
#[cfg(target_os = "macos")]
fn bsd_info(pid: libc::pid_t) -> Option<libc::proc_bsdinfo> {
    // SAFETY: a plain C struct of integers and byte arrays: all zeros is a valid value.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: `info` holds `size` bytes, the most the call writes.
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (n == size).then_some(info)
}

/// True for a process that has exited and waits to be reaped
#[cfg(target_os = "macos")]
fn zombie(pid: libc::pid_t) -> bool {
    const SZOMB: u32 = 5; // <sys/proc.h>
    bsd_info(pid).is_none_or(|i| i.pbi_status == SZOMB)
}

/// True when process `pid` runs Seatbelt's `/usr/bin/sandbox-exec` (Codex starts every command through it; it
/// enters the sandbox, then runs the command)
#[cfg(target_os = "macos")]
fn is_sandbox_exec(pid: libc::pid_t) -> bool {
    let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer holds PROC_PIDPATHINFO_MAXSIZE bytes, the most the call writes.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    n > 0 && &buf[..n as usize] == b"/usr/bin/sandbox-exec"
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    /// libsystem_sandbox: with no operation, 1 when process `pid` runs in a sandbox (Codex runs every command in its
    /// Seatbelt sandbox; MCP servers and its helpers run outside it)
    fn sandbox_check(pid: libc::pid_t, operation: *const libc::c_char, filter: libc::c_int, ...) -> libc::c_int;
}

/// True when process `pid` runs in a sandbox
#[cfg(target_os = "macos")]
fn sandboxed(pid: libc::pid_t) -> bool {
    // SAFETY: no operation name and no filter arguments: the call only looks the process up.
    unsafe { sandbox_check(pid, std::ptr::null(), 0) == 1 }
}

// Folder chats run on macOS only (Codex's Seatbelt sandbox): elsewhere [`Workspace::new`] refuses them, so these
// are never asked anything real (they keep the crate building and testing on the Linux CI).
#[cfg(not(target_os = "macos"))]
fn children(_parent: u32) -> Vec<libc::pid_t> {
    vec![]
}

#[cfg(not(target_os = "macos"))]
fn sandboxed(_pid: libc::pid_t) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
fn is_sandbox_exec(_pid: libc::pid_t) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
fn group_members(_group: libc::pid_t) -> Vec<libc::pid_t> {
    vec![]
}

#[cfg(not(target_os = "macos"))]
fn zombie(_pid: libc::pid_t) -> bool {
    true
}

#[cfg(not(target_os = "macos"))]
pub fn track_children(_parent: u32, _seen: &Mutex<HashSet<libc::pid_t>>, _gone: &std::sync::atomic::AtomicBool) {}

// ---- the app's record of its folder chats (rule 2) ----

/// Most folder chats kept in the record
pub const MAX_RECORDED: usize = 10_000;

/// Largest record file read or written (bytes); the oldest chats go first to stay under it
pub const MAX_RECORD_BYTES: usize = 8 << 20;

/// `(thread id, real folder path)` of every folder chat the app started, in `<app data>/folder-chats/record.json`:
/// a private folder (0700, this user's, not a link) and a private file (0600). This record, never `thread/list`,
/// decides which folder chats are the app's. A file that is not exactly what the app writes is refused, and never
/// overwritten.
pub struct FolderRecord {
    dir: PathBuf,
    file: PathBuf,
    lock: Mutex<()>,
}

#[derive(serde::Serialize)]
struct RecordedChat {
    thread: String,
    folder: PathBuf,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    archived: bool,
}

impl FolderRecord {
    pub fn at(app_data: &Path) -> Self {
        let dir = app_data.join("folder-chats");
        Self { file: dir.join("record.json"), dir, lock: Mutex::new(()) }
    }

    fn unsafe_record(&self) -> CodexError {
        CodexError::UnsafeFolder(self.file.to_string_lossy().into_owned())
    }

    /// The record's folder: made (0700) if missing; it must be a real folder of this user's that no one else can use
    fn private_dir(&self) -> Result<(), CodexError> {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        let unsafe_dir = || CodexError::UnsafeFolder(self.dir.to_string_lossy().into_owned());
        if let Some(parent) = self.dir.parent() {
            std::fs::create_dir_all(parent).map_err(|_| unsafe_dir())?;
        }
        match std::fs::DirBuilder::new().mode(0o700).create(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(unsafe_dir()),
            _ => {}
        }
        let meta = std::fs::symlink_metadata(&self.dir).map_err(|_| unsafe_dir())?;
        if !meta.file_type().is_dir() || meta.permissions().mode() & 0o777 != 0o700 || meta.uid() != crate::codex::user_id() {
            return Err(unsafe_dir());
        }
        Ok(())
    }

    fn read(&self) -> Result<Vec<RecordedChat>, CodexError> {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        self.private_dir()?;
        let meta = match std::fs::symlink_metadata(&self.file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            other => other.map_err(|_| self.unsafe_record())?,
        };
        if !meta.file_type().is_file() || meta.permissions().mode() & 0o077 != 0 || meta.uid() != crate::codex::user_id() || meta.len() > MAX_RECORD_BYTES as u64 {
            return Err(self.unsafe_record());
        }
        let text = std::fs::read_to_string(&self.file).map_err(|_| self.unsafe_record())?;
        let doc: Value = serde_json::from_str(&text).map_err(|_| self.unsafe_record())?;
        if doc["version"] != 1 {
            return Err(self.unsafe_record());
        }
        let chats = doc["chats"].as_array().ok_or_else(|| self.unsafe_record())?;
        // every entry as the app writes it, or the whole file is refused (an entry dropped here would be lost when
        // the record is written next)
        let entry = |c: &Value| {
            let thread = c["thread"].as_str().filter(|t| valid_id(t))?;
            let folder = c["folder"].as_str().filter(|f| f.starts_with('/'))?;
            let archived = c.get("archived").map_or(Some(false), Value::as_bool)?;
            Some(RecordedChat { thread: thread.to_owned(), folder: PathBuf::from(folder), archived })
        };
        chats.iter().map(entry).collect::<Option<Vec<_>>>().ok_or_else(|| self.unsafe_record())
    }

    fn doc(chats: &[RecordedChat]) -> String {
        json!({ "version": 1, "chats": chats }).to_string()
    }

    fn stage(&self, chats: &[RecordedChat]) -> Result<PathBuf, CodexError> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let doc = Self::doc(chats);
        if doc.len() > MAX_RECORD_BYTES {
            return Err(self.unsafe_record()); // never written: it could not be read back
        }
        let tmp = self.file.with_extension(format!("json.{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|_| self.unsafe_record())?;
        let written = out.write_all(doc.as_bytes()).and_then(|_| out.sync_all());
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(self.unsafe_record());
        }
        Ok(tmp)
    }

    fn commit(&self, tmp: &Path) -> Result<(), CodexError> {
        if std::fs::rename(tmp, &self.file).is_err() {
            let _ = std::fs::remove_file(tmp);
            return Err(self.unsafe_record());
        }
        Ok(())
    }

    fn write(&self, chats: &[RecordedChat]) -> Result<(), CodexError> {
        self.commit(&self.stage(chats)?)
    }

    /// Every recorded folder chat, newest first
    pub fn chats(&self) -> Result<Vec<(String, PathBuf)>, CodexError> {
        let _l = self.lock.lock().unwrap();
        Ok(self.read()?.into_iter().rev().filter(|c| !c.archived).map(|c| (c.thread, c.folder)).collect())
    }

    /// The ownership record can lag Codex after a lost reply or failed write.
    /// The active and archived lists take status from Codex.
    pub(crate) fn owned(&self) -> Result<Vec<(String, PathBuf)>, CodexError> {
        let _l = self.lock.lock().unwrap();
        Ok(self.read()?.into_iter().rev().map(|c| (c.thread, c.folder)).collect())
    }

    /// The recorded folder of `thread`
    pub fn folder_of(&self, thread: &str) -> Result<Option<PathBuf>, CodexError> {
        Ok(self.location(thread)?.filter(|(_, archived)| !archived).map(|(folder, _)| folder))
    }

    pub(crate) fn location(&self, thread: &str) -> Result<Option<(PathBuf, bool)>, CodexError> {
        let _l = self.lock.lock().unwrap();
        Ok(self.read()?.into_iter().find(|c| c.thread == thread).map(|c| (c.folder, c.archived)))
    }

    pub fn add(&self, thread: &str, folder: &Path) -> Result<(), CodexError> {
        let _l = self.lock.lock().unwrap();
        let mut chats = self.read()?;
        chats.retain(|c| c.thread != thread);
        chats.push(RecordedChat { thread: thread.to_owned(), folder: folder.to_owned(), archived: false });
        let over = chats.len().saturating_sub(MAX_RECORDED);
        chats.drain(..over); // the oldest go first
        while chats.len() > 1 && Self::doc(&chats).len() > MAX_RECORD_BYTES {
            let drop = (chats.len() / 10).max(1).min(chats.len() - 1); // also the oldest, a tenth at a time
            chats.drain(..drop);
        }
        self.write(&chats)
    }

    pub fn remove(&self, thread: &str) -> Result<(), CodexError> {
        let _l = self.lock.lock().unwrap();
        let mut chats = self.read()?;
        let before = chats.len();
        chats.retain(|c| c.thread != thread);
        if chats.len() == before { Ok(()) } else { self.write(&chats) }
    }

    /// Prepare the private replacement before asking Codex. Failed RPCs leave
    /// the original record in place. The final rename publishes the change.
    pub(crate) fn change_after(&self, thread: &str, archived: Option<bool>, change: impl FnOnce() -> Result<(), CodexError>) -> Result<(), CodexError> {
        let _l = self.lock.lock().unwrap();
        let mut chats = self.read()?;
        let at = chats.iter().position(|c| c.thread == thread).ok_or(CodexError::NotOurs)?;
        match archived {
            Some(value) => chats[at].archived = value,
            None => { chats.remove(at); }
        }
        let tmp = self.stage(&chats)?;
        if let Err(e) = change() {
            let _ = std::fs::remove_file(tmp);
            return Err(e);
        }
        self.commit(&tmp).map_err(|_| CodexError::RecordUpdate)
    }
}

// ---- folder chats ----

/// One open folder chat: its conversation (on its own process, which keeps its private folder) and its folder's
/// real path
pub struct FolderChat {
    pub conversation: Arc<Conversation>,
    pub folder: PathBuf,
}

/// Starts and reopens folder chats
pub struct Workspace {
    program: String,
    guard: Guard,
    record: FolderRecord,
}

impl Workspace {
    /// `app_data`: the app's data folder (the record lives there); `chats`: the text-only chats folder (both are
    /// refused as work folders and denied to Codex)
    pub fn new(program: &str, app_data: &Path, chats: &Path) -> Result<Self, CodexError> {
        if !cfg!(target_os = "macos") {
            return Err(CodexError::Unsafe("folder chats need macOS (Stop must be able to end a running command)"));
        }
        Ok(Self::with(program, Guard::new(app_data, chats)?, FolderRecord::at(app_data)))
    }

    /// Only [`Workspace::new`] (which refuses systems where Stop cannot end a command) and the tests make one
    fn with(program: &str, guard: Guard, record: FolderRecord) -> Self {
        Self { program: program.to_owned(), guard, record }
    }

    /// A workspace for other modules' tests: any real folder inside `root` (not `root` itself) is a work folder;
    /// the record lives in `root/data`, the deny list under `root/home`
    #[cfg(test)]
    pub(crate) fn for_tests(program: &str, root: &Path) -> Self {
        let base = std::fs::canonicalize(root).unwrap();
        let inside = base.clone();
        let check: Checker = Box::new(move |p| {
            let meta = std::fs::symlink_metadata(p).map_err(|_| FolderRefusal::CannotCheck)?;
            if meta.file_type().is_symlink() {
                return Err(FolderRefusal::Symlink);
            }
            let real = std::fs::canonicalize(p).map_err(|_| FolderRefusal::CannotCheck)?;
            if !real.is_dir() {
                return Err(FolderRefusal::NotDirectory);
            }
            if !real.starts_with(&inside) || real == inside || real.starts_with(inside.join("data")) || real.starts_with(inside.join("home")) {
                return Err(FolderRefusal::System);
            }
            Ok(real)
        });
        Self::with(program, Guard::with(check, &base.join("home"), &base.join("data")), FolderRecord::at(&base.join("data")))
    }

    pub fn guard(&self) -> &Guard {
        &self.guard
    }

    pub fn record(&self) -> &FolderRecord {
        &self.record
    }

    /// A new folder chat in `folder` (checked by rule 3 first). It is recorded at once; Codex saves it from its first turn.
    /// `notes` gives the owner's saved notes (S11) for the folder's real path.
    pub fn new_chat(&self, folder: &Path, timeout: Duration, handle: &StartHandle, notes: impl FnOnce(&Path) -> String) -> Result<FolderChat, CodexError> {
        let deadline = Instant::now() + timeout;
        let folder = self.guard.folder(folder).map_err(CodexError::FolderRefused)?;
        let (proc, dir) = self.open(&folder, deadline, handle)?;
        let started = proc.request("thread/start", thread_start_params(&folder, &notes(&folder)), deadline)?;
        check_effective(&started, &folder)?;
        let id = started["thread"]["id"].as_str().filter(|id| valid_id(id)).ok_or(CodexError::Protocol("thread/start without a thread id"))?.to_owned();
        let lane = proc.lane(&id)?;
        self.record.add(&id, &folder)?;
        let conversation = Conversation::on(&proc, id, lane, false, Arc::default()).with_dir(dir);
        Ok(FolderChat { conversation: Arc::new(conversation), folder })
    }

    /// Opens a recorded folder chat again: the record names its folder, which must pass rule 3 again and still be the
    /// same real path; then a new folder process resumes it, its settings are checked, and its latest turns are
    /// loaded. [`CodexError::Missing`] when Codex cannot resume it; the record still keeps it.
    pub fn open_chat(&self, id: &str, turns: Arc<Turns>, timeout: Duration, handle: &StartHandle) -> Result<(FolderChat, Vec<HistoryTurn>), CodexError> {
        let deadline = Instant::now() + timeout;
        if !valid_id(id) {
            return Err(CodexError::BadId);
        }
        let (recorded, _) = self.record.location(id)?.ok_or(CodexError::NotOurs)?;
        let folder = self.guard.folder(&recorded).map_err(CodexError::FolderRefused)?;
        if folder != recorded {
            return Err(CodexError::Unsafe("the chat's folder is not the same folder any more"));
        }
        let (proc, dir) = self.open(&folder, deadline, handle)?;
        let lane = proc.lane(id)?;
        // -32600 is Codex's error for any bad request, not only a missing chat: the record keeps the chat (the owner
        // can remove it from the list)
        let resumed = match proc.request("thread/resume", thread_resume_params(id, &folder), deadline) {
            Err(CodexError::Rpc { code: -32600, .. }) => return Err(CodexError::Missing),
            other => other?,
        };
        check_effective(&resumed, &folder)?;
        let history = history_of(&proc, id, deadline)?;
        turns.mark_saved();
        let conversation = Conversation::on(&proc, id.to_owned(), lane, false, turns).with_dir(dir);
        Ok((FolderChat { conversation: Arc::new(conversation), folder }, history))
    }

    /// A checked folder process for `folder`. The first start (core environment, MCP servers as configured) reads
    /// which MCP servers the user has; with any, it starts again with each forced to `prompt` and the environment
    /// variables they declare. Its config is then checked from its private folder and from `folder`.
    fn open(&self, folder: &Path, deadline: Instant, handle: &StartHandle) -> Result<(Arc<Proc>, WorkDir), CodexError> {
        let closed = |e| if handle.cancelled() { CodexError::Closed } else { e };
        let dir = WorkDir::new()?;
        let get = |n: &str| std::env::var(n).ok();
        // `again`: the start with the MCP servers: the first start, a moment before, already found Codex signed in
        // (S10 PR 4: account/read took 1.4 s of each 1.5 s start)
        let start = |mcp: &Mcp, again: bool| -> Result<Proc, CodexError> {
            let env = folder_env(get, &mcp.env_vars);
            let proc = handle.spawn(|| Proc::spawn_with(&self.program, &dir.0, folder_args(self.guard.deny(), mcp), Some((folder, &env))))?;
            proc.handshake_with(folder_initialize_params(), deadline, !again)?;
            Ok(proc)
        };
        let read = |proc: &Proc, cwd: &Path| proc.request("config/read", json!({ "cwd": cwd, "includeLayers": true }), deadline);
        let mut proc = start(&Mcp::default(), false).map_err(closed)?;
        let deny = self.guard.deny();
        let mcp = check_folder_config(&read(&proc, &dir.0).map_err(closed)?, deny, None)?;
        let mut again: Vec<&Path> = vec![folder];
        if !mcp.names.is_empty() || !mcp.tools.is_empty() {
            drop(proc); // stopped before the next one starts
            proc = start(&mcp, true).map_err(closed)?;
            again.insert(0, &dir.0);
        }
        for cwd in again {
            let again = check_folder_config(&read(&proc, cwd).map_err(closed)?, deny, Some(&mcp))?;
            if again.names != mcp.names {
                return Err(CodexError::Unsafe("the MCP servers changed while the folder chat started"));
            }
        }
        Ok((Arc::new(proc), dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{FolderFake, SHORT};
    use std::os::unix::fs::{symlink, PermissionsExt};

    /// A test root standing in for the user's projects: `check` accepts real folders inside it only
    struct Root(PathBuf);
    impl Root {
        fn new() -> Self {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("aw-ws-{}-{n}", std::process::id()));
            std::fs::create_dir_all(p.join("project")).unwrap();
            std::fs::create_dir_all(p.join("home/.ssh")).unwrap();
            std::fs::create_dir_all(p.join("data")).unwrap();
            Self(std::fs::canonicalize(p).unwrap())
        }
        fn project(&self) -> PathBuf {
            self.0.join("project")
        }
        fn guard(&self) -> Guard {
            let root = self.0.clone();
            let refused = self.0.join("refused");
            let check: Checker = Box::new(move |p| {
                let meta = std::fs::symlink_metadata(p).map_err(|_| FolderRefusal::CannotCheck)?;
                if meta.file_type().is_symlink() {
                    return Err(FolderRefusal::Symlink);
                }
                let real = std::fs::canonicalize(p).map_err(|_| FolderRefusal::CannotCheck)?;
                if !real.is_dir() {
                    return Err(FolderRefusal::NotDirectory);
                }
                if !real.starts_with(&root) || real == root || real.starts_with(&refused) {
                    return Err(FolderRefusal::System);
                }
                Ok(real)
            });
            Guard::with(check, &self.0.join("home"), &self.0.join("data"))
        }
        fn workspace(&self, fake: &FolderFake) -> Workspace {
            Workspace::with(&fake.program(), self.guard(), FolderRecord::at(&self.0.join("data")))
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn schema(file: &str) -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("codex-schema/0.169.0").join(file);
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn assert_fits(value: &Value, schema: &Value) {
        let props = schema["properties"].as_object().unwrap();
        for key in value.as_object().unwrap().keys() {
            assert!(props.contains_key(key), "{key} is not in the schema");
        }
        for key in schema["required"].as_array().into_iter().flatten() {
            assert!(value.get(key.as_str().unwrap()).is_some(), "required {key} missing");
        }
    }

    // ---- settings ----

    #[test]
    fn the_folder_process_turns_codexs_own_barrier_on() {
        let deny = vec![PathBuf::from("/Users/a/.ssh"), PathBuf::from("/Users/a/we\"ird")];
        let mcp = Mcp { names: vec!["demo".into()], tools: vec![("demo".into(), "echo".into())], env_vars: vec![] };
        let args = folder_args(&deny, &mcp).join(" ");
        for part in ["--disable exec_permission_approvals", "--disable guardian_approval", "--disable goals", "--disable sleep_tool", "--disable unified_exec"] {
            assert!(args.contains(part), "missing {part}");
        }
        assert!(!args.contains("--disable request_permissions_tool") && !args.contains("--disable shell_tool") && !args.contains("--disable code_mode_host "));
        assert!(args.contains("-c features.request_permissions_tool=true"));
        assert!(args.contains("approval_policy={granular={sandbox_approval=false, rules=false, skill_approval=false, request_permissions=true, mcp_elicitations=true}}"));
        assert!(args.contains("default_permissions=\"aw_folder\""));
        assert!(args.contains(r#""/Users/a/.ssh"="deny""#) && args.contains(r#""/Users/a/we\"ird"="deny""#));
        assert!(args.contains(r#"":workspace_roots"={"."="write", "**/*.env"="deny", "**/*.env.*"="deny"}"#));
        assert!(args.contains("network={enabled=false}"));
        assert!(args.contains("mcp_servers.demo.default_tools_approval_mode=\"prompt\""));
        assert!(args.contains("mcp_servers.demo.tools.echo.approval_mode=\"prompt\""), "a tool's own mode wins over the default");
        assert!(!args.contains("sandbox_mode") && !args.contains("glob_scan_max_depth"), "sandbox_mode would switch the profile off");
        assert_eq!(FEATURES_OFF.len(), FEATURES_OFF.iter().collect::<HashSet<_>>().len(), "no feature twice");
    }

    #[test]
    fn toml_strings_are_escaped() {
        assert_eq!(toml_str("a\"b\\c\nd\u{7f}"), "\"a\\\"b\\\\c\\u000Ad\\u007F\"");
    }

    #[test]
    fn the_environment_keeps_core_and_declared_variables_only() {
        let env = |n: &str| ["HOME", "PATH", "AWS_SECRET", "DEMO_TOKEN", "1BAD"].contains(&n).then(|| format!("v-{n}"));
        let names: Vec<String> = folder_env(env, &["DEMO_TOKEN".into(), "1BAD".into(), "A-B".into()]).into_iter().map(|(k, _)| k).collect();
        assert_eq!(names, ["HOME", "PATH", "DEMO_TOKEN"]);
    }

    /// The deny list the settings tests use
    fn deny() -> Vec<PathBuf> {
        vec![PathBuf::from("/Users/a/.ssh"), PathBuf::from("/Users/a/Library")]
    }

    fn forced() -> Mcp {
        Mcp { names: vec!["demo".into()], tools: vec![("demo".into(), "echo".into())], env_vars: vec![] }
    }

    /// A `config/read` the way Codex 0.169.0 answers it with every folder setting taken (read back from the real
    /// Codex: docs/stories/S10-work-folder.md, PR 2a round 2)
    fn good_config() -> Value {
        let mut fs = profile_filesystem(&deny());
        fs.insert("glob_scan_max_depth".into(), Value::Null);
        let mut network = json!({ "enabled": false });
        for k in ["proxy_url", "enable_socks5", "socks_url", "mode", "domains", "unix_sockets", "allow_local_binding", "mitm"] {
            network[k] = Value::Null;
        }
        let mut features = serde_json::Map::new();
        for f in FEATURES_OFF {
            features.insert(f.into(), json!(false));
        }
        features.insert(FEATURE_ON.into(), json!(true));
        json!({
            "config": {
                "approval_policy": granular(), "approvals_reviewer": "user", "web_search": "cached", "project_doc_max_bytes": 0,
                "allow_symlinked_codex_home": false, "shell_environment_policy": { "inherit": "core" }, "default_permissions": PROFILE,
                "allow_login_shell": false, "notify": [], "hooks": { "PreToolUse": [], "Stop": [] }, "check_for_update_on_startup": false,
                "history": { "persistence": "none", "max_bytes": null },
                "permissions": { PROFILE: { "description": null, "extends": ":workspace", "workspace_roots": null, "filesystem": fs, "network": network } },
                "sandbox_workspace_write": { "network_access": false, "writable_roots": [], "exclude_slash_tmp": true, "exclude_tmpdir_env_var": true },
                "features": features,
                "mcp_servers": { "demo": { "command": "demo-mcp", "enabled": true, "default_tools_approval_mode": "prompt", "env_vars": ["DEMO_TOKEN"],
                                           "tools": { "echo": { "approval_mode": "prompt" } } } },
            },
            "origins": { "mcp_servers.demo.command": { "name": { "type": "user", "file": "/u/.codex/config.toml" }, "version": "1" } },
            "layers": [{ "name": { "type": "user", "file": "/u/.codex/config.toml" }, "version": "1", "config": {} },
                       { "name": { "type": "project", "dotCodexFolder": "/p/.codex" }, "version": "1", "config": {}, "disabledReason": "add /p as a trusted project" }],
        })
    }

    #[test]
    fn a_checked_config_gives_the_mcp_servers_their_tools_and_variables() {
        let mcp = check_folder_config(&good_config(), &deny(), Some(&forced())).unwrap();
        assert_eq!(mcp, Mcp { env_vars: vec!["DEMO_TOKEN".into()], ..forced() });
        let mut c = good_config();
        c["config"]["mcp_servers"]["demo"]["default_tools_approval_mode"] = json!("auto");
        c["config"]["mcp_servers"]["demo"]["tools"]["echo"]["approval_mode"] = json!("approve");
        assert_eq!(check_folder_config(&c, &deny(), None).unwrap().tools, forced().tools, "the first read only collects");
        assert!(matches!(check_folder_config(&c, &deny(), Some(&forced())), Err(CodexError::Unsafe(_))));
        let none = Mcp::default();
        assert!(matches!(check_folder_config(&good_config(), &deny(), Some(&none)), Err(CodexError::Unsafe(_))), "a server we did not force");
        // an HTTP server's token and header variables are kept too
        let mut http = good_config();
        http["config"]["mcp_servers"]["demo"]["bearer_token_env_var"] = json!("DEMO_BEARER");
        http["config"]["mcp_servers"]["demo"]["env_http_headers"] = json!({ "X-Key": "DEMO_HEADER" });
        assert_eq!(check_folder_config(&http, &deny(), Some(&forced())).unwrap().env_vars, ["DEMO_TOKEN", "DEMO_BEARER", "DEMO_HEADER"]);
    }

    #[test]
    fn the_config_check_fails_closed() {
        type Change = Box<dyn Fn(&mut Value)>;
        let cases: Vec<(&str, Change)> = vec![
            ("sandbox_mode anywhere", Box::new(|c| c["config"]["sandbox_mode"] = json!("workspace-write"))),
            ("another policy", Box::new(|c| c["config"]["approval_policy"] = json!("on-request"))),
            ("granular with sandbox prompts", Box::new(|c| c["config"]["approval_policy"]["granular"]["sandbox_approval"] = json!(true))),
            ("another reviewer", Box::new(|c| c["config"]["approvals_reviewer"] = json!("auto_review"))),
            ("live web search", Box::new(|c| c["config"]["web_search"] = json!("live"))),
            ("another profile", Box::new(|c| c["config"]["default_permissions"] = json!(":workspace"))),
            ("network in the legacy keys", Box::new(|c| c["config"]["sandbox_workspace_write"]["network_access"] = json!(true))),
            ("a feature on", Box::new(|c| c["config"]["features"]["exec_permission_approvals"] = json!(true))),
            ("a feature missing", Box::new(|c| { c["config"]["features"].as_object_mut().unwrap().remove("goals"); })),
            ("the permission tool off", Box::new(|c| c["config"]["features"][FEATURE_ON] = json!(false))),
            ("a project layer in use", Box::new(|c| c["layers"][1]["disabledReason"] = Value::Null)),
            ("no layers", Box::new(|c| c["layers"] = Value::Null)),
            ("an MCP server from a project", Box::new(|c| c["origins"]["mcp_servers.demo.command"]["name"]["type"] = json!("project"))),
            ("an odd MCP name", Box::new(|c| c["config"]["mcp_servers"] = json!({ "a.b": { "command": "x" } }))),
            ("an MCP tool approved", Box::new(|c| c["config"]["mcp_servers"]["demo"]["tools"]["echo"]["approval_mode"] = json!("approve"))),
            ("an MCP tool with no mode", Box::new(|c| c["config"]["mcp_servers"]["demo"]["tools"]["echo"] = json!({}))),
            ("an MCP tool we did not force", Box::new(|c| c["config"]["mcp_servers"]["demo"]["tools"]["other"] = json!({ "approval_mode": "prompt" }))),
            ("an odd MCP tool name", Box::new(|c| c["config"]["mcp_servers"]["demo"]["tools"] = json!({ "a.b": { "approval_mode": "prompt" } }))),
            ("the profile with a merged writable folder", Box::new(|c| c["config"]["permissions"][PROFILE]["filesystem"]["/Users/a/x"] = json!("write"))),
            ("the profile without a deny entry", Box::new(|c| { c["config"]["permissions"][PROFILE]["filesystem"].as_object_mut().unwrap().remove("/Users/a/.ssh"); })),
            ("the profile's folder writable for .env", Box::new(|c| c["config"]["permissions"][PROFILE]["filesystem"][":workspace_roots"]["**/*.env"] = json!("write"))),
            ("the profile with a glob depth", Box::new(|c| c["config"]["permissions"][PROFILE]["filesystem"]["glob_scan_max_depth"] = json!(1))),
            ("the profile with more roots", Box::new(|c| c["config"]["permissions"][PROFILE]["workspace_roots"] = json!(["/Users/a"]))),
            ("the profile on another base", Box::new(|c| c["config"]["permissions"][PROFILE]["extends"] = json!(":danger-no-sandbox"))),
            ("the profile with network", Box::new(|c| c["config"]["permissions"][PROFILE]["network"]["enabled"] = json!(true))),
            ("the profile with domains", Box::new(|c| c["config"]["permissions"][PROFILE]["network"]["domains"] = json!({ "example.com": "allow" }))),
            ("the profile with an unknown key", Box::new(|c| c["config"]["permissions"][PROFILE]["extra"] = json!(true))),
            ("no profile contents", Box::new(|c| c["config"]["permissions"] = Value::Null)),
            ("a login shell", Box::new(|c| c["config"]["allow_login_shell"] = json!(true))),
            ("a notify command", Box::new(|c| c["config"]["notify"] = json!(["say"]))),
            ("a hook", Box::new(|c| c["config"]["hooks"]["Stop"] = json!([{ "command": "x" }]))),
            ("history saved", Box::new(|c| c["config"]["history"]["persistence"] = json!("save-all"))),
            ("update checks", Box::new(|c| c["config"]["check_for_update_on_startup"] = json!(true))),
        ];
        for (what, change) in cases {
            let mut c = good_config();
            change(&mut c);
            assert!(check_folder_config(&c, &deny(), Some(&forced())).is_err(), "{what} must stop the chat");
        }
        assert!(check_folder_config(&good_config(), &deny()[..1], Some(&forced())).is_err(), "another deny list");
    }

    #[test]
    fn thread_replies_must_show_the_profile_policy_reviewer_and_folder() {
        let root = Root::new();
        let ok = json!({ "activePermissionProfile": { "id": PROFILE }, "approvalPolicy": granular(), "approvalsReviewer": "user", "cwd": root.project() });
        assert!(check_effective(&ok, &root.project()).is_ok());
        for (key, value) in [("activePermissionProfile", json!({ "id": ":workspace" })), ("approvalPolicy", json!("on-request")), ("approvalsReviewer", json!("auto_review")), ("cwd", json!(root.0))] {
            let mut bad = ok.clone();
            bad[key] = value;
            assert!(check_effective(&bad, &root.project()).is_err(), "{key}");
        }
        let mut missing = ok.clone();
        missing.as_object_mut().unwrap().remove("activePermissionProfile");
        assert!(check_effective(&missing, &root.project()).is_err());
    }

    #[test]
    fn folder_requests_match_the_schema() {
        let start = thread_start_params(Path::new("/tmp/x"), "");
        assert_fits(&start, &schema("v2/ThreadStartParams.json"));
        assert!(start.get("sandbox").is_none());
        assert_fits(&thread_resume_params("01a23c62-33c1-7d61-99f5-20e3981d2012", Path::new("/tmp/x")), &schema("v2/ThreadResumeParams.json"));
        assert_fits(&json!({ "cwd": "/tmp/x", "includeLayers": true }), &schema("v2/ConfigReadParams.json"));
        let init = folder_initialize_params();
        assert_fits(&init, &schema("experimental/InitializeParams.json"));
        assert_fits(&init["capabilities"], &schema("experimental/InitializeParams.json")["definitions"]["InitializeCapabilities"]);
        // the granular policy has every required field of the schema's GranularAskForApproval
        let policy = &schema("v2/ThreadStartParams.json")["definitions"]["AskForApproval"]["oneOf"][1]["properties"]["granular"];
        assert_fits(&granular()["granular"], policy);
        for file in ["experimental/ThreadStartResponse.json", "experimental/ThreadResumeResponse.json"] {
            assert!(schema(file)["properties"].get("activePermissionProfile").is_some(), "{file}");
        }
    }

    // ---- rule 8 ----

    #[test]
    fn a_file_in_a_checked_folder_passes_as_its_real_path() {
        let root = Root::new();
        let g = root.guard();
        std::fs::write(root.project().join("notes.md"), "x").unwrap();
        let file = root.project().join("notes.md");
        assert_eq!(g.path(file.to_str().unwrap(), Access::Write), Some(Grant { path: file.clone(), access: Access::Write }));
        assert_eq!(g.path(root.project().join("new.txt").to_str().unwrap(), Access::Read).unwrap().access, Access::Read);
    }

    #[test]
    fn the_filter_refuses_everything_else() {
        let root = Root::new();
        let g = root.guard();
        let p = root.project();
        std::fs::create_dir_all(p.join("sub")).unwrap();
        std::fs::create_dir_all(p.join(".git")).unwrap();
        std::fs::create_dir_all(root.0.join("refused")).unwrap();
        std::fs::write(root.0.join("home/.ssh/id"), "x").unwrap();
        symlink(p.join("sub"), p.join("link-dir")).unwrap();
        std::fs::write(p.join("real.txt"), "x").unwrap();
        symlink(p.join("real.txt"), p.join("link.txt")).unwrap();
        let s = |x: PathBuf| x.to_string_lossy().into_owned();
        // a folder named in other case is the same folder on macOS (refused by name); elsewhere it doesn't exist
        const CASE_FOLDED: &str = if cfg!(target_os = "macos") { "protected" } else { "no_folder" };
        // and why, for the Blocked line (S10 PR 4)
        for (what, raw, why) in [
            ("relative", "project/a.txt".to_owned(), "not_plain"),
            ("dot dot", format!("{}/sub/../a.txt", s(p.clone())), "not_plain"),
            ("dot", format!("{}/./a.txt", s(p.clone())), "not_plain"),
            ("double slash", format!("{}//a.txt", s(p.clone())), "not_plain"),
            ("trailing slash", format!("{}/real.txt/", s(p.clone())), "not_plain"),
            ("a folder", s(p.join("sub")), "not_file"),
            ("a new file in a missing folder", s(p.join("missing/a.txt")), "no_folder"),
            ("a link on the way", s(p.join("link-dir/a.txt")), "link"),
            ("a link as the file", s(p.join("link.txt")), "link"),
            (".env", s(p.join(".env")), "protected"),
            ("x.env", s(p.join("prod.env")), "protected"),
            (".env.local", s(p.join("sub/.env.local")), "protected"),
            ("inside .git", s(p.join(".git/config")), "protected"),
            (".codex", s(p.join(".codex")), "protected"),
            (".aws", s(p.join(".aws/credentials")), "no_folder"), // no .aws folder yet: refused before its name is looked at
            // macOS compares names without case: these are the same files
            (".ENV", s(p.join(".ENV")), "protected"),
            (".Env.local", s(p.join(".Env.local")), "protected"),
            ("prod.ENV", s(p.join("prod.ENV")), "protected"),
            (".GIT", s(p.join(".GIT/config")), CASE_FOLDED),
            (".Codex", s(p.join(".Codex")), "protected"),
            (".awſ (long s)", s(p.join(".awſ")), "protected"),
            ("the deny list in other case", s(root.0.join("home/.SSH/id")), CASE_FOLDED),
            ("the deny list", s(root.0.join("home/.ssh/id")), "protected"),
            ("a refused folder", s(root.0.join("refused/a.txt")), "system"),
            // macOS: /etc is a link to /private/etc; elsewhere the folder is outside the root
            ("outside the root", "/etc/hosts".to_owned(), if cfg!(target_os = "macos") { "link" } else { "system" }),
            ("the root itself", s(root.0.join("a.txt")), "system"),
        ] {
            assert_eq!(g.check_path(&raw, Access::Write), Err(why), "{what}: {raw}");
            assert_eq!(g.path(&raw, Access::Write), None, "{what}: {raw}");
        }
    }

    /// S10 PR 4: the app's own guard names why /Users/Shared is refused (owned by root on macOS: rule 3)
    #[test]
    fn a_file_in_a_folder_owned_by_root_is_refused_as_not_owned() {
        use std::os::unix::fs::MetadataExt;
        let shared = Path::new("/Users/Shared");
        if std::fs::metadata(shared).map_or(true, |m| m.uid() != 0) {
            return; // not macOS, or set up otherwise
        }
        let root = Root::new();
        let g = Guard::new(&root.0.join("data"), &root.0.join("data/chats")).unwrap();
        assert_eq!(g.check_path("/Users/Shared/notes.txt", Access::Write), Err("not_owned"));
    }

    #[test]
    fn the_deny_list_is_real_paths_even_where_nothing_exists_yet() {
        let root = Root::new();
        std::fs::create_dir_all(root.0.join("real")).unwrap();
        symlink(root.0.join("real"), root.0.join("alias")).unwrap();
        let check: Checker = Box::new(|_| Err(FolderRefusal::CannotCheck));
        let g = Guard::with(check, &root.0.join("alias/home"), &root.0.join("alias/missing/data"));
        assert!(g.deny().contains(&root.0.join("real/missing/data")), "{:?}", g.deny());
        assert!(g.deny().contains(&root.0.join("real/home/.ssh")));
        let check: Checker = Box::new(|_| Err(FolderRefusal::CannotCheck));
        let twice = Guard::with(check, &root.0.join("home"), &root.0.join("home/.ssh"));
        assert_eq!(twice.deny().len(), HOME_DENY.len(), "no entry twice");
    }

    #[test]
    fn only_plain_path_entries_are_granted_and_the_answer_fits_the_schema() {
        let root = Root::new();
        let g = root.guard();
        let file = root.project().join("a.txt");
        let request = json!({
            "network": { "enabled": true },
            "fileSystem": {
                "read": ["/etc"], "write": [file], "globScanMaxDepth": 9,
                "entries": [
                    { "path": { "type": "path", "path": file }, "access": "write" },
                    { "path": { "type": "path", "path": file }, "access": "write" },
                    { "path": { "type": "glob_pattern", "pattern": "**/*" }, "access": "write" },
                    { "path": { "type": "special", "value": { "kind": "root" } }, "access": "read" },
                    { "path": { "type": "path", "path": file }, "access": "deny" },
                    { "path": { "type": "path", "path": "/etc/hosts" }, "access": "read" },
                ],
            },
        });
        let grants = g.grants(&request);
        assert_eq!(grants, [Grant { path: file.clone(), access: Access::Write }]);
        let answer = grant_answer(&grants);
        assert_eq!(answer["scope"], "turn");
        assert!(answer["permissions"].get("network").is_none());
        assert_eq!(answer["permissions"]["fileSystem"]["write"], json!([file]));
        assert!(answer["permissions"]["fileSystem"].get("read").is_none() && answer["permissions"]["fileSystem"].get("globScanMaxDepth").is_none());
        let response = schema("PermissionsRequestApprovalResponse.json");
        assert_fits(&answer, &response);
        assert!(response["definitions"]["PermissionGrantScope"]["enum"].as_array().unwrap().contains(&json!("turn")), "{}", response["definitions"]);
        assert_eq!(grant_answer(&[]), json!({ "permissions": {}, "scope": "turn" }));
        assert!(g.grants(&json!({ "fileSystem": { "write": [file] } })).is_empty(), "the legacy lists alone grant nothing");
    }

    #[test]
    fn a_patch_passes_only_when_every_path_does() {
        let root = Root::new();
        let g = root.guard();
        let (a, b) = (root.project().join("a.rs"), root.project().join(".env"));
        let add = json!({ "type": "add" });
        assert_eq!(g.patch(&json!([{ "path": a, "kind": add }])), Some(vec![a.clone()]));
        assert_eq!(g.patch(&json!([{ "path": a, "kind": add }, { "path": b, "kind": add }])), None);
        assert_eq!(g.patch(&json!([])), None);
        assert_eq!(g.patch(&json!(null)), None);
        // Security #75: an update that moves the file is checked (and shown) at its target too
        let moved = root.project().join("b.rs");
        let to = |target: &Value| json!([{ "path": a, "kind": { "type": "update", "move_path": target } }]);
        assert_eq!(g.patch(&to(&json!(moved))), Some(vec![a.clone(), moved.clone()]));
        assert_eq!(g.patch(&to(&json!(a))), Some(vec![a.clone()]), "the same path once");
        assert_eq!(g.patch(&to(&Value::Null)), Some(vec![a.clone()]));
        for refused in [
            json!(b),
            json!(root.project().join(".git/hooks/pre-commit")),
            json!(root.0.join("home/.ssh/authorized_keys")),
            json!("/etc/hosts"),
            json!("relative.rs"),
            json!(7),
        ] {
            assert_eq!(g.patch(&to(&refused)), None, "{refused}");
        }
        // only the kinds Codex 0.169.0 sends
        for kind in [json!(null), json!({}), json!({ "type": "rename", "move_path": moved }), json!("add")] {
            assert_eq!(g.patch(&json!([{ "path": a, "kind": kind }])), None, "{kind}");
        }
        assert!(g.still_writable(&[a.clone(), moved.clone()]) && !g.still_writable(&[a.clone(), b.clone()]));
    }

    // ---- activity ----

    #[test]
    fn escapes_and_control_characters_are_removed() {
        assert_eq!(plain("\u{1b}[31mred\u{1b}[0m ok\u{7}\r\n\u{1b}]8;;https://x\u{1b}\\link\u{1b}]8;;\u{7}\ttab\u{9b}2Jz"), "red ok\nlink\ttabz");
        assert_eq!(plain("a\u{202E}fdp.exe\u{202C}\u{2066}b\u{2069}\u{200F}c\u{61C}ไทย 👍🏽"), "afdp.exebcไทย 👍🏽", "bidirectional controls go");
        // a long output keeps its end, from a line start (Tester #76)
        let out = format!("first\n{}\nlast line\n", "x".repeat(MAX_ACTIVITY_TEXT));
        let (tail, cut) = plain_tail(&out);
        assert!(cut && tail.ends_with("last line\n") && !tail.contains("first") && tail.len() <= MAX_ACTIVITY_TEXT, "{}", tail.len());
        assert_eq!(plain_tail("short\u{1b}[0m"), ("short".into(), false));
        assert_eq!(plain_tail("…an output that starts so"), ("…an output that starts so".into(), false), "only the flag says cut");
        let long = "é".repeat(MAX_ACTIVITY_TEXT);
        let cut = plain(&long);
        assert!(cut.len() <= MAX_ACTIVITY_TEXT + 3 && cut.ends_with('…'));
    }

    #[test]
    fn each_kind_of_activity_is_read_as_plain_text() {
        let cmd = Activity::read(&json!({ "method": "item/completed", "params": { "item": {
            "type": "commandExecution", "id": "c1", "status": "failed", "command": "/bin/zsh -c 'ls'", "cwd": "/p",
            "exitCode": 3, "durationMs": 12, "aggregatedOutput": "\u{1b}[1mhi\u{1b}[0m", "processId": "x" } } })).unwrap();
        assert_eq!((cmd.kind, cmd.phase, cmd.status.as_deref()), ("command", "completed", Some("failed")));
        assert_eq!(cmd.detail, json!({ "command": "/bin/zsh -c 'ls'", "cwd": "/p", "exitCode": 3, "durationMs": 12, "output": "hi", "outputCut": false }));
        let delta = Activity::read(&json!({ "method": "item/commandExecution/outputDelta", "params": { "itemId": "c1", "delta": "a\u{1b}[2Kb" } })).unwrap();
        assert_eq!((delta.phase, delta.detail["delta"].as_str()), ("output", Some("ab")));
        let patch = Activity::read(&json!({ "method": "item/started", "params": { "item": { "type": "fileChange", "id": "f1", "status": "inProgress",
            "changes": [{ "path": "/p/a", "kind": { "type": "add" }, "diff": "+x" }] } } })).unwrap();
        assert_eq!(patch.detail["changes"][0], json!({ "path": "/p/a", "kind": "add", "diff": "+x" }));
        let web = Activity::read(&json!({ "method": "item/completed", "params": { "item": { "type": "webSearch", "id": "w1", "query": "rust",
            "results": [{ "title": "T", "url": "https://r", "snippet": "s" }] } } })).unwrap();
        assert_eq!(web.detail, json!({ "query": "rust", "results": [{ "title": "T", "url": "https://r" }], "action": null }));
        // no `results` (most searches): null, not an empty list; an opened page keeps its URL
        let page = Activity::read(&json!({ "method": "item/completed", "params": { "item": { "type": "webSearch", "id": "w2", "query": "",
            "action": { "type": "openPage", "url": "https://www.iana.org/\u{1b}[31m" } } } })).unwrap();
        assert_eq!(page.detail, json!({ "query": "", "results": null, "action": { "type": "openPage", "url": "https://www.iana.org/", "pattern": null } }));
        let mcp = Activity::read(&json!({ "method": "item/completed", "params": { "item": { "type": "mcpToolCall", "id": "m1", "status": "completed",
            "server": "s", "tool": "echo", "arguments": { "text": "hi" }, "result": { "content": [{ "type": "text", "text": "echo: hi" }] } } } })).unwrap();
        assert_eq!(mcp.detail["result"], json!(["echo: hi"]));
        assert_eq!(mcp.detail["arguments"], json!("{\"text\":\"hi\"}"));
        let diff = Activity::read(&json!({ "method": "turn/diff/updated", "params": { "turnId": "u1", "diff": "--- a" } })).unwrap();
        assert_eq!((diff.kind, diff.item.as_str()), ("diff", "u1"));
        assert!(Activity::read(&json!({ "method": "item/completed", "params": { "item": { "type": "agentMessage", "id": "a" } } })).is_none());
    }

    // ---- Stop ----

    #[test]
    fn this_process_is_not_sandboxed() {
        assert!(!sandboxed(std::process::id() as libc::pid_t));
    }

    #[cfg(target_os = "macos")] // Seatbelt (sandbox-exec, sandbox_check)
    #[test]
    fn only_sandboxed_group_leaders_of_the_parent_are_killed() {
        use std::os::unix::process::CommandExt;
        // a command in a sandbox, as Codex runs it; and a helper outside it (as an MCP server runs)
        let spawn = |sandboxed: bool| {
            let mut c = std::process::Command::new(if sandboxed { "/usr/bin/sandbox-exec" } else { "/bin/sh" });
            if sandboxed {
                c.args(["-p", "(version 1)(allow default)", "/bin/sh"]);
            }
            c.args(["-c", "sleep 30 & sleep 30"]).process_group(0);
            c.spawn().unwrap()
        };
        let (mut command, mut helper) = (spawn(true), spawn(false));
        let group = command.id() as libc::pid_t;
        // a command that has just started: still sandbox-exec, not in the sandbox yet (held there, suspended)
        let entering = spawn_suspended_sandbox_exec();
        std::thread::sleep(Duration::from_millis(200)); // the background sleep has started
        assert!(!sandboxed(entering) && is_sandbox_exec(entering));
        let groups = command_groups(std::process::id());
        assert!(groups.contains(&group) && groups.contains(&entering), "{groups:?}");
        assert!(!groups.contains(&(helper.id() as libc::pid_t)));
        kill_command_groups(std::process::id());
        command.wait().unwrap();
        let mut status = 0;
        // SAFETY: our own child; reaps it.
        assert_eq!(unsafe { libc::waitpid(entering, &mut status, 0) }, entering);
        // SAFETY: signal 0 checks the group only.
        assert_ne!(unsafe { libc::kill(-group, 0) }, 0, "the whole group is gone, the background sleep too");
        assert!(helper.try_wait().unwrap().is_none(), "a child outside the sandbox is left alone");
        // SAFETY: our own test child's group.
        unsafe { libc::kill(-(helper.id() as libc::pid_t), libc::SIGKILL) };
        helper.wait().unwrap();
    }

    /// `/usr/bin/sandbox-exec … /bin/sleep 30` started suspended (macOS `POSIX_SPAWN_START_SUSPENDED`) in its own
    /// process group: it stays sandbox-exec, outside the sandbox, until it is killed
    #[cfg(target_os = "macos")]
    fn spawn_suspended_sandbox_exec() -> libc::pid_t {
        use std::ffi::CString;
        let args: Vec<CString> = ["/usr/bin/sandbox-exec", "-p", "(version 1)(allow default)", "/bin/sleep", "30"].iter().map(|a| CString::new(*a).unwrap()).collect();
        let mut argv: Vec<*mut libc::c_char> = args.iter().map(|a| a.as_ptr().cast_mut()).collect();
        argv.push(std::ptr::null_mut());
        let env: [*mut libc::c_char; 1] = [std::ptr::null_mut()];
        let mut pid: libc::pid_t = 0;
        // SAFETY: the attributes live on this stack frame and are destroyed after the call; argv and env end with
        // null and their strings outlive the call.
        unsafe {
            let mut attr: libc::posix_spawnattr_t = std::mem::zeroed();
            assert_eq!(libc::posix_spawnattr_init(&mut attr), 0);
            assert_eq!(libc::posix_spawnattr_setflags(&mut attr, (libc::POSIX_SPAWN_SETPGROUP | libc::POSIX_SPAWN_START_SUSPENDED) as libc::c_short), 0);
            assert_eq!(libc::posix_spawnattr_setpgroup(&mut attr, 0), 0);
            let r = libc::posix_spawn(&mut pid, args[0].as_ptr(), std::ptr::null(), &attr, argv.as_ptr(), env.as_ptr());
            libc::posix_spawnattr_destroy(&mut attr);
            assert_eq!(r, 0);
        }
        pid
    }

    // ---- the record ----

    #[test]
    fn the_record_keeps_folder_chats_privately() {
        let root = Root::new();
        let r = FolderRecord::at(&root.0.join("data"));
        let (a, b) = ("01a23c62-33c1-7d61-99f5-20e3981d2012", "01a23c62-33c1-7d61-99f5-20e3981d2013");
        assert_eq!(r.chats().unwrap(), vec![]);
        r.add(a, &root.project()).unwrap();
        r.add(b, Path::new("/elsewhere")).unwrap();
        r.add(a, &root.project()).unwrap(); // again: moves to the front, not twice
        assert_eq!(r.chats().unwrap().iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), [a, b]);
        assert_eq!(r.folder_of(b).unwrap(), Some(PathBuf::from("/elsewhere")));
        let mode = |p: &str| std::fs::metadata(root.0.join(p)).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode("data/folder-chats"), mode("data/folder-chats/record.json")), (0o700, 0o600));
        r.remove(b).unwrap();
        assert_eq!(r.folder_of(b).unwrap(), None);
        assert!(std::fs::read_dir(root.0.join("data/folder-chats")).unwrap().count() == 1, "no temp file left");
        // the app data folder may not exist yet
        let fresh = FolderRecord::at(&root.0.join("new/data"));
        fresh.add(a, &root.project()).unwrap();
        assert_eq!(fresh.chats().unwrap().len(), 1);
    }

    #[test]
    fn an_unsafe_record_file_is_refused() {
        let root = Root::new();
        let file = root.0.join("data/folder-chats/record.json");
        let r = FolderRecord::at(&root.0.join("data"));
        assert!(r.chats().unwrap().is_empty()); // makes the private folder
        std::fs::write(&file, "{\"version\": 1, \"chats\": []}").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(r.chats(), Err(CodexError::UnsafeFolder(_))), "readable by others");
        std::fs::remove_file(&file).unwrap();
        std::fs::write(root.0.join("elsewhere.json"), "{\"version\": 1, \"chats\": []}").unwrap();
        symlink(root.0.join("elsewhere.json"), &file).unwrap();
        assert!(matches!(r.chats(), Err(CodexError::UnsafeFolder(_))), "a link");
        std::fs::remove_file(&file).unwrap();
        std::fs::write(&file, "not json").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(r.chats().is_err() && r.add("01a23c62-33c1-7d61-99f5-20e3981d2012", Path::new("/x")).is_err(), "never overwritten");
        // well-formed JSON that is not exactly what the app writes: refused whole, never rewritten without an entry
        let good = r#"{"thread": "01a23c62-33c1-7d61-99f5-20e3981d2012", "folder": "/p"}"#;
        for doc in [
            format!(r#"{{"chats": [{good}]}}"#),
            format!(r#"{{"version": 2, "chats": [{good}]}}"#),
            format!(r#"{{"version": 1, "chats": [{good}, {{"thread": "not-an-id", "folder": "/p"}}]}}"#),
            format!(r#"{{"version": 1, "chats": [{good}, {{"thread": "01a23c62-33c1-7d61-99f5-20e3981d2013", "folder": "relative"}}]}}"#),
            format!(r#"{{"version": 1, "chats": [{good}, {{"thread": "01a23c62-33c1-7d61-99f5-20e3981d2013"}}]}}"#),
        ] {
            std::fs::write(&file, &doc).unwrap();
            assert!(r.chats().is_err() && r.add("01a23c62-33c1-7d61-99f5-20e3981d2014", Path::new("/x")).is_err(), "{doc}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), doc, "left as it was");
        }
    }

    #[test]
    fn the_record_stays_small_enough_to_read_back() {
        let root = Root::new();
        let r = FolderRecord::at(&root.0.join("data"));
        let long = PathBuf::from(format!("/{}", "x".repeat(4000)));
        let id = |n: usize| format!("01a23c62-33c1-7d61-99f5-{n:012x}");
        let many: Vec<_> = (0..2_500).map(|n| RecordedChat { thread: id(n), folder: long.clone(), archived: false }).collect();
        assert!(FolderRecord::doc(&many).len() > MAX_RECORD_BYTES);
        assert!(r.chats().unwrap().is_empty()); // makes the private folder
        r.write(&many[..1]).unwrap();
        assert!(r.write(&many).is_err(), "a file that could not be read back is never written");
        // adding trims the oldest instead
        let file = root.0.join("data/folder-chats/record.json");
        // the most entries that fit (every entry is the same size), so one more is too many
        let per = FolderRecord::doc(&many[..2]).len() - FolderRecord::doc(&many[..1]).len();
        let full = (MAX_RECORD_BYTES - (FolderRecord::doc(&many[..1]).len() - per)) / per;
        assert!(FolderRecord::doc(&many[..full]).len() <= MAX_RECORD_BYTES && FolderRecord::doc(&many[..=full]).len() > MAX_RECORD_BYTES);
        std::fs::write(&file, FolderRecord::doc(&many[..full])).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        r.add(&id(2_499), &long).unwrap();
        let kept = r.chats().unwrap();
        assert!(kept.len() < full && kept[0].0 == id(2_499), "the newest stays, the oldest went");
        assert!(std::fs::metadata(root.0.join("data/folder-chats/record.json")).unwrap().len() <= MAX_RECORD_BYTES as u64);
    }

    #[test]
    fn the_record_folder_must_be_private() {
        let root = Root::new();
        let dir = root.0.join("data/folder-chats");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let r = FolderRecord::at(&root.0.join("data"));
        assert!(matches!(r.chats(), Err(CodexError::UnsafeFolder(_))), "open to others");
        std::fs::remove_dir(&dir).unwrap();
        std::fs::create_dir_all(root.0.join("other")).unwrap();
        std::fs::set_permissions(root.0.join("other"), std::fs::Permissions::from_mode(0o700)).unwrap();
        symlink(root.0.join("other"), &dir).unwrap();
        assert!(matches!(r.chats(), Err(CodexError::UnsafeFolder(_))), "a link");
        assert!(r.add("01a23c62-33c1-7d61-99f5-20e3981d2012", Path::new("/x")).is_err());
        assert_eq!(std::fs::read_dir(root.0.join("other")).unwrap().count(), 0, "nothing written through the link");
    }

    // ---- with the fake folder app-server (tests/fake-codex-folder.py) ----

    fn new_chat(ws: &Workspace, root: &Root) -> Result<FolderChat, CodexError> {
        ws.new_chat(&root.project(), SHORT, &StartHandle::default(), |_| String::new())
    }

    #[test]
    fn a_new_folder_chat_starts_checked_and_is_recorded() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let ws = root.workspace(&fake);
        let chat = new_chat(&ws, &root).unwrap();
        assert_eq!(chat.folder, root.project());
        assert_eq!(ws.record().folder_of(chat.conversation.thread_id()).unwrap(), Some(root.project()));
        let start = fake.request("thread/start");
        assert_eq!(start["cwd"], json!(root.project()));
        assert_eq!(start["approvalPolicy"], granular());
        assert!(start.get("sandbox").is_none() && start["developerInstructions"].as_str().unwrap().contains("Never ask to run a command outside the sandbox"));
        assert_eq!(fake.request("initialize")["capabilities"]["experimentalApi"], true);
        let reads: Vec<Value> = fake.requests("config/read");
        assert_eq!(reads.len(), 2, "from the private folder, then from the chat's folder");
        assert!(reads.iter().all(|r| r["includeLayers"] == true));
        assert_eq!(reads[1]["cwd"], json!(root.project()));
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn the_folder_process_gets_only_the_core_environment() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let _chat = new_chat(&root.workspace(&fake), &root).unwrap();
        let env = fake.env();
        assert!(env.contains(&"HOME".to_owned()) && env.contains(&"PATH".to_owned()));
        assert!(!env.iter().any(|k| k.starts_with("CARGO") || k.starts_with("RUST")), "{env:?}");
    }

    #[test]
    fn with_mcp_servers_it_starts_again_with_each_forced_to_prompt_and_their_variables() {
        let (root, fake) = (Root::new(), FolderFake::new("mcp"));
        let _chat = new_chat(&root.workspace(&fake), &root).unwrap();
        assert_eq!(fake.start_count(), 2);
        // S10 PR 4: the sign-in is checked once (account/read took 1.4 s of each start on the real Codex)
        assert_eq!((fake.requests("initialize").len(), fake.requests("account/read").len()), (2, 1));
        assert!(fake.args().contains("mcp_servers.demo.default_tools_approval_mode=\"prompt\""));
        assert!(fake.args().contains("mcp_servers.demo.tools.echo.approval_mode=\"prompt\""), "the tool the user approved asks too");
        assert!(fake.env().contains(&"CARGO_MANIFEST_DIR".to_owned()), "the variable the server declares");
        assert!(!fake.env().contains(&"CARGO_PKG_NAME".to_owned()));
    }

    #[test]
    fn unsafe_folder_processes_never_start_a_thread() {
        for mode in ["sandbox_set", "project_layer", "mcp_from_project", "feature_on", "wrong_profile", "no_profile", "profile_merged", "login_shell"] {
            let (root, fake) = (Root::new(), FolderFake::new(mode));
            let err = new_chat(&root.workspace(&fake), &root).err().unwrap_or_else(|| panic!("{mode} started"));
            assert!(matches!(err, CodexError::Unsafe(_)), "{mode}: {err:?}");
            if !mode.ends_with("profile") {
                assert!(fake.requests("thread/start").is_empty(), "{mode}");
            }
            assert!(root.workspace(&fake).record().chats().unwrap().is_empty(), "{mode} was recorded");
            fake.assert_none_running();
        }
    }

    #[test]
    fn a_refused_folder_starts_nothing() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        std::fs::create_dir_all(root.0.join("refused")).unwrap();
        let err = root.workspace(&fake).new_chat(&root.0.join("refused"), SHORT, &StartHandle::default(), |_| String::new()).err().unwrap();
        assert_eq!(err, CodexError::FolderRefused(FolderRefusal::System));
        assert_eq!(err.kind(), "folder_refused");
        assert!(fake.never_started());
    }

    #[test]
    fn a_turn_passes_its_activity_on_and_every_request_is_declined() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let chat = new_chat(&root.workspace(&fake), &root).unwrap();
        let mut seen = vec![];
        let turn = chat.conversation.turns().begin(1, SHORT).unwrap();
        let answer = chat.conversation.run_with(&turn, "do work", |_| {}, |m| seen.extend(Activity::read(m))).unwrap();
        drop(turn);
        let kinds: Vec<(&str, &str)> = seen.iter().map(|a| (a.kind, a.phase)).collect();
        assert_eq!(kinds, [("command", "started"), ("command", "output"), ("command", "completed"), ("fileChange", "started"), ("fileChange", "completed"), ("diff", "updated"), ("webSearch", "completed"), ("mcpToolCall", "completed")]);
        assert_eq!(seen[2].detail["output"], "hi\n");
        // the fake reports what came back to each server request
        assert_eq!(answer.last().unwrap(), "permissions={\"permissions\":{},\"scope\":\"turn\"} command=decline patch=decline mcp=decline");
    }

    #[cfg(target_os = "macos")] // Seatbelt (sandbox-exec, sandbox_check)
    #[test]
    fn stop_kills_the_running_command_of_this_chat_only() {
        let root = Root::new();
        std::fs::create_dir_all(root.0.join("project2")).unwrap();
        let (fa, fb) = (FolderFake::new("ok"), FolderFake::new("ok"));
        let a = new_chat(&root.workspace(&fa), &root).unwrap();
        let b = root.workspace(&fb).new_chat(&root.0.join("project2"), SHORT, &StartHandle::default(), |_| String::new()).unwrap();
        let run = |chat: &FolderChat| {
            let turn = chat.conversation.turns().begin(1, SHORT).unwrap();
            let r = chat.conversation.run_with(&turn, "slow command", |_| {}, |_| {});
            drop(turn);
            r
        };
        std::thread::scope(|s| {
            let ra = s.spawn(|| run(&a));
            let rb = s.spawn(|| run(&b));
            fa.wait_until(|| fa.command_group().is_some());
            fb.wait_until(|| fb.command_group().is_some());
            a.conversation.stop();
            assert_eq!(ra.join().unwrap(), Err(CodexError::Stopped));
            let ga = fa.command_group().unwrap();
            fa.wait_until(|| !group_alive(ga));
            assert!(group_alive(fb.command_group().unwrap()), "the other chat's command goes on");
            b.conversation.stop();
            assert_eq!(rb.join().unwrap(), Err(CodexError::Stopped));
        });
        let gb = fb.command_group().unwrap();
        fb.wait_until(|| !group_alive(gb));
        assert!(!root.project().join("late").exists());
    }

    #[cfg(target_os = "macos")] // Seatbelt (sandbox-exec, sandbox_check)
    #[test]
    fn closing_a_folder_chat_kills_its_command_before_codex() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let chat = Arc::new(new_chat(&root.workspace(&fake), &root).unwrap());
        let c2 = chat.clone();
        let worker = std::thread::spawn(move || {
            let turn = c2.conversation.turns().begin(1, SHORT).unwrap();
            let r = c2.conversation.run_with(&turn, "slow command", |_| {}, |_| {});
            drop(turn);
            r
        });
        fake.wait_until(|| fake.command_group().is_some());
        chat.conversation.close();
        assert!(worker.join().unwrap().is_err());
        let group = fake.command_group().unwrap();
        // gone well before its 30 s sleep ends (its zombies may take a moment to be reaped)
        fake.wait_until(|| !group_alive(group));
        drop(chat);
        fake.assert_none_running();
    }

    /// Stop lists the stopped turn's commands at once and ends only those; the next turn begins after that clean-up
    /// and its own command is left alone
    #[cfg(target_os = "macos")] // Seatbelt (sandbox-exec, sandbox_check)
    #[test]
    fn the_next_turn_begins_after_the_clean_up_and_keeps_its_command() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let chat = new_chat(&root.workspace(&fake), &root).unwrap();
        let slow_turn = |label| {
            std::thread::scope(|s| {
                let worker = s.spawn(|| {
                    let turn = chat.conversation.turns().begin(label, SHORT).unwrap();
                    chat.conversation.run_with(&turn, "slow command", |_| {}, |_| {})
                });
                fake.wait_until(|| fake.command_group().is_some());
                let group = fake.command_group().unwrap();
                chat.conversation.stop();
                assert_eq!(worker.join().unwrap(), Err(CodexError::Stopped));
                group
            })
        };
        let first = slow_turn(1);
        // the next turn: Busy only while the first one's commands are still being ended
        let until = Instant::now() + Duration::from_secs(3);
        let turn = loop {
            match chat.conversation.turns().begin(2, SHORT) {
                Ok(turn) => break turn,
                Err(CodexError::Busy) if Instant::now() < until => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => panic!("{e:?}"),
            }
        };
        assert!(!group_alive(first), "the first turn's command was ended before the next turn began");
        std::thread::scope(|s| {
            let worker = s.spawn(|| chat.conversation.run_with(&turn, "slow command", |_| {}, |_| {}));
            fake.wait_until(|| fake.command_group().is_some_and(|g| g != first));
            let second = fake.command_group().unwrap();
            std::thread::sleep(Duration::from_millis(1_500)); // longer than any clean-up of the first turn
            assert!(group_alive(second), "the next turn's command is left alone");
            chat.conversation.stop();
            assert_eq!(worker.join().unwrap(), Err(CodexError::Stopped));
            fake.wait_until(|| !group_alive(second));
        });
        drop(turn);
        drop(chat);
        fake.assert_none_running();
    }

    /// Runs `text` in a new turn of `chat` on its own thread until the fake's command has started; then `act`, and
    /// the turn's result
    #[cfg(target_os = "macos")]
    fn with_command(chat: &FolderChat, fake: &FolderFake, text: &str, act: impl FnOnce(i32)) -> Result<Vec<String>, CodexError> {
        std::thread::scope(|s| {
            let worker = s.spawn(|| {
                let turn = chat.conversation.turns().begin(1, SHORT).unwrap();
                chat.conversation.run_with(&turn, text, |_| {}, |_| {})
            });
            fake.wait_until(|| fake.command_group().is_some());
            act(fake.command_group().unwrap());
            worker.join().unwrap()
        })
    }

    /// A shell that exits at once leaves its background job in the group, adopted by launchd: Stop still ends it
    /// (the tracker saw the shell start)
    #[cfg(target_os = "macos")]
    #[test]
    fn stop_ends_a_group_whose_leader_exited_first() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let chat = new_chat(&root.workspace(&fake), &root).unwrap();
        let mut group = 0;
        let result = with_command(&chat, &fake, "orphan command", |g| {
            group = g;
            // the leader is gone and its job lives on, outside Codex's children
            fake.wait_until(|| !group_members(g).contains(&g) && !group_members(g).is_empty());
            assert!(chat.conversation.command_groups().contains(&g), "known as this chat's");
            chat.conversation.stop();
        });
        assert_eq!(result, Err(CodexError::Stopped));
        fake.wait_until(|| !group_alive(group));
        drop(chat);
        fake.assert_none_running();
        assert!(!root.project().join("late").exists());
    }

    /// A job that left the folder (`cd /`) before its shell exited is still ended: its group was seen while the
    /// shell ran
    #[cfg(target_os = "macos")]
    #[test]
    fn stop_ends_a_group_seen_earlier_whose_job_left_the_folder() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let chat = new_chat(&root.workspace(&fake), &root).unwrap();
        let mut group = 0;
        let result = with_command(&chat, &fake, "tracked command", |g| {
            group = g;
            fake.wait_until(|| !group_members(g).contains(&g) && !group_members(g).is_empty()); // the shell exited (0.3 s)
            assert!(chat.conversation.command_groups().contains(&g), "still this chat's, outside the folder");
            chat.conversation.stop();
        });
        assert_eq!(result, Err(CodexError::Stopped));
        fake.wait_until(|| !group_alive(group));
        drop(chat);
        fake.assert_none_running();
    }

    /// Codex starts another command while the Stop comes in: the stopped turn's end looks again and ends it too
    #[cfg(target_os = "macos")]
    #[test]
    fn a_command_started_during_stop_is_ended_too() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let chat = new_chat(&root.workspace(&fake), &root).unwrap();
        let result = with_command(&chat, &fake, "command during stop", |_| chat.conversation.stop());
        assert_eq!(result, Err(CodexError::Stopped));
        let (first, second) = (fake.command_group().unwrap(), fake.command_group2().expect("the fake started a second command"));
        fake.wait_until(|| !group_alive(first) && !group_alive(second));
        drop(chat);
        fake.assert_none_running();
    }

    /// A per-turn Stop pauses Codex only while it lists and signals the groups (Lead, 2b): Codex runs again after it
    /// and answers the next turn
    #[cfg(target_os = "macos")]
    #[test]
    fn stop_pauses_codex_only_briefly() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let chat = new_chat(&root.workspace(&fake), &root).unwrap();
        let mut group = 0;
        let result = with_command(&chat, &fake, "slow command", |g| {
            group = g;
            chat.conversation.stop();
        });
        assert_eq!(result, Err(CodexError::Stopped));
        fake.wait_until(|| !group_alive(group));
        const SSTOP: u32 = 4; // <sys/proc.h>
        let pid = chat.conversation.process_id() as libc::pid_t;
        assert_ne!(bsd_info(pid).map(|i| i.pbi_status), Some(SSTOP), "Codex was resumed");
        // the next turn may begin once the Stop's clean-up thread is done (Busy until then)
        let until = Instant::now() + SHORT;
        let turn = loop {
            match chat.conversation.turns().begin(2, SHORT) {
                Err(CodexError::Busy) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
                other => break other.unwrap(),
            }
        };
        assert!(chat.conversation.run_with(&turn, "hello", |_| {}, |_| {}).is_ok(), "and answers");
        drop(turn);
        drop(chat);
        fake.assert_none_running();
    }

    /// Two chats in the same folder (Tester #75): closing one, or stopping its own command, never ends the other's
    /// command, also one whose leader exited first; the other chat's own Stop does
    #[cfg(target_os = "macos")]
    #[test]
    fn two_chats_in_one_folder_never_end_each_others_commands() {
        let (root, fake, fake2) = (Root::new(), FolderFake::new("ok"), FolderFake::new("ok"));
        let chat = new_chat(&root.workspace(&fake), &root).unwrap();
        let mut group = 0;
        let result = with_command(&chat, &fake, "orphan command", |g| {
            group = g;
            fake.wait_until(|| !group_members(g).contains(&g) && !group_members(g).is_empty());
            // the other chat, in the same folder, stops its own command
            let other = new_chat(&root.workspace(&fake2), &root).unwrap();
            assert_eq!(other.folder, chat.folder);
            assert!(!other.conversation.command_groups().contains(&g), "not the other chat's");
            let mut its = 0;
            let stopped = with_command(&other, &fake2, "slow command", |g2| {
                its = g2;
                other.conversation.stop();
            });
            assert_eq!(stopped, Err(CodexError::Stopped));
            fake2.wait_until(|| !group_alive(its));
            // and it is closed
            let again = new_chat(&root.workspace(&fake2), &root).unwrap();
            again.conversation.close();
            drop((other, again));
            std::thread::sleep(Duration::from_millis(300));
            assert!(group_alive(g), "the first chat's command still runs");
            chat.conversation.stop();
        });
        assert_eq!(result, Err(CodexError::Stopped));
        fake.wait_until(|| !group_alive(group));
        drop(chat);
        fake.assert_none_running();
        fake2.assert_none_running();
    }

    /// Closing a chat ends a group whose leader exited first, too (the process is paused first, so it starts nothing)
    #[cfg(target_os = "macos")]
    #[test]
    fn closing_ends_a_group_whose_leader_exited_first() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let chat = new_chat(&root.workspace(&fake), &root).unwrap();
        let mut group = 0;
        let result = with_command(&chat, &fake, "orphan command", |g| {
            group = g;
            fake.wait_until(|| !group_members(g).contains(&g) && !group_members(g).is_empty());
            chat.conversation.close();
        });
        assert!(result.is_err());
        fake.wait_until(|| !group_alive(group));
        drop(chat);
        fake.assert_none_running();
    }

    /// Lead #75: the ownership check runs right before each signal. A group that is not (or no longer) all sandboxed
    /// gets neither SIGTERM nor SIGKILL, and group ids 0, 1 and below are never signalled.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_group_that_is_not_sandboxed_never_gets_a_signal() {
        use std::os::unix::process::CommandExt;
        assert!(!may_signal(0) && !may_signal(1) && !may_signal(-1) && !may_signal(-42));
        let mut plain = std::process::Command::new("/bin/sleep").arg("30").process_group(0).spawn().unwrap();
        let group = plain.id() as i32;
        assert!(!may_signal(group), "not sandboxed");
        end_groups(&[group]);
        assert!(group_alive(group) && plain.try_wait().unwrap().is_none(), "left alone");
        plain.kill().unwrap();
        plain.wait().unwrap();
    }

    #[cfg(target_os = "macos")]
    fn group_alive(group: i32) -> bool {
        // SAFETY: signal 0 checks the group only.
        unsafe { libc::kill(-group, 0) == 0 }
    }

    /// The real Codex 0.169.0 takes every folder setting and passes every check (no model turn, so nothing is saved
    /// and no MCP server starts). Run by hand: `cargo test real_codex -- --ignored`.
    #[test]
    #[ignore = "needs the real codex 0.169.0, signed in"]
    fn real_codex_takes_the_folder_settings() {
        let root = Root::new();
        let ws = Workspace::with("codex", root.guard(), FolderRecord::at(&root.0.join("data")));
        let chat = ws.new_chat(&root.project(), Duration::from_secs(60), &StartHandle::default(), |_| String::new()).expect("the real Codex refused the folder settings");
        assert_eq!(chat.folder, root.project());
        let id = chat.conversation.thread_id().to_owned();
        drop(chat);
        let again = ws.open_chat(&id, Arc::default(), Duration::from_secs(60), &StartHandle::default());
        assert!(matches!(again, Ok(_) | Err(CodexError::Missing)), "{:?}", again.err()); // never saved: no turn
    }

    /// Stop ends a real command that Codex runs in its sandbox, and the folder gets nothing written outside it. One
    /// short model turn. Run by hand: `cargo test real_codex -- --ignored`.
    #[cfg(target_os = "macos")] // Seatbelt (sandbox-exec, sandbox_check)
    #[test]
    #[ignore = "needs the real codex 0.169.0, signed in; one model turn"]
    fn real_codex_stop_kills_the_sandboxed_command() {
        let root = Root::new();
        let ws = Workspace::with("codex", root.guard(), FolderRecord::at(&root.0.join("data")));
        let chat = ws.new_chat(&root.project(), Duration::from_secs(60), &StartHandle::default(), |_| String::new()).unwrap();
        let codex = chat.conversation.process_id();
        let found = std::sync::atomic::AtomicI32::new(0);
        std::thread::scope(|s| {
            let worker = s.spawn(|| {
                let turn = chat.conversation.turns().begin(1, Duration::from_secs(120)).unwrap();
                chat.conversation.run_with(&turn, "Run this exact shell command once and wait for it: (sleep 50; touch late) & sleep 60", |_| {}, |_| {})
            });
            let until = Instant::now() + Duration::from_secs(90);
            while Instant::now() < until {
                // SAFETY: getpgid reads the process table only.
                if let Some(&g) = children(codex).iter().find(|&&p| unsafe { libc::getpgid(p) } == p && sandboxed(p)) {
                    found.store(g, std::sync::atomic::Ordering::SeqCst);
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let group = found.load(std::sync::atomic::Ordering::SeqCst);
            assert_ne!(group, 0, "Codex never ran the command in its sandbox");
            chat.conversation.stop();
            assert_eq!(worker.join().unwrap(), Err(CodexError::Stopped));
            let gone = Instant::now() + Duration::from_secs(5);
            while group_alive(group) && Instant::now() < gone {
                std::thread::sleep(Duration::from_millis(50));
            }
            assert!(!group_alive(group), "the command's group outlived Stop");
        });
        // the turn saved this test thread in Codex's history: deleted, so nothing of the test is left
        let id = chat.conversation.thread_id().to_owned();
        assert!(chat.conversation.request("thread/delete", json!({ "threadId": id })).is_ok());
        drop(chat);
        assert!(!root.project().join("late").exists());
    }

    #[test]
    fn a_recorded_chat_reopens_in_its_folder_with_the_settings_checked() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let ws = root.workspace(&fake);
        let id = new_chat(&ws, &root).unwrap().conversation.thread_id().to_owned();
        let (chat, history) = ws.open_chat(&id, Arc::default(), SHORT, &StartHandle::default()).unwrap();
        assert_eq!(chat.folder, root.project());
        assert!(history.is_empty(), "the fake keeps no turns");
        let resume = fake.request("thread/resume");
        assert_eq!((resume["threadId"].as_str(), &resume["approvalPolicy"]), (Some(id.as_str()), &granular()));
        assert!(resume.get("developerInstructions").is_none() && resume.get("sandbox").is_none());
        assert!(chat.conversation.turns().saved());
    }

    #[test]
    fn reopening_fails_closed() {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let ws = root.workspace(&fake);
        let open = |id: &str| ws.open_chat(id, Arc::default(), SHORT, &StartHandle::default()).err().unwrap();
        assert_eq!(open("not-an-id"), CodexError::BadId);
        assert_eq!(open("01a23c62-33c1-7d61-99f5-20e3981d2099"), CodexError::NotOurs, "not in the record");
        let id = new_chat(&ws, &root).unwrap().conversation.thread_id().to_owned();
        // the folder became a link: refused by rule 3 before any process starts
        let starts = fake.start_count();
        std::fs::rename(root.project(), root.0.join("moved")).unwrap();
        symlink(root.0.join("moved"), root.project()).unwrap();
        assert_eq!(open(&id), CodexError::FolderRefused(FolderRefusal::Symlink));
        assert_eq!(fake.start_count(), starts);
        std::fs::remove_file(root.project()).unwrap();
        std::fs::rename(root.0.join("moved"), root.project()).unwrap();
        // Codex cannot resume it (-32600, which Codex also uses for other bad requests): the record keeps it
        let gone = FolderFake::new("resume_missing");
        let ws2 = Workspace::with(&gone.program(), root.guard(), FolderRecord::at(&root.0.join("data")));
        assert_eq!(ws2.open_chat(&id, Arc::default(), SHORT, &StartHandle::default()).err().unwrap(), CodexError::Missing);
        assert_eq!(ws2.record().folder_of(&id).unwrap(), Some(root.project()));
    }
}

//! The folder process's settings: the permission profile, the features turned off, the arguments and environment, and the checks of what Codex reads back.

use super::*;
use crate::codex::{feature_off, no_sub_agents, NO_SUB_AGENTS};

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
pub const HOME_DENY: [&str; 19] = [
    ".claude.json", ".ssh", ".codex", ".aws", ".gnupg", ".kube", ".config", "Library", ".docker", ".npmrc", ".netrc", ".pypirc",
    ".git-credentials", ".claude", ".gemini", ".agents", ".password-store", ".1password", ".local",
];

/// Environment variables a folder process keeps (everything else is dropped); MCP servers add the names they declare
pub(crate) const CORE_ENV: [&str; 10] = ["HOME", "USER", "LOGNAME", "PATH", "SHELL", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "CODEX_HOME"];

/// Told to Codex at `thread/start` (it survives `thread/resume`, which cannot replace it: S10 probe 8)
pub(super) const INSTRUCTIONS: &str = "Commands run in a sandbox: writes only inside the working folder, no network. Never ask to \
run a command outside the sandbox (that is always declined). When you need more, ask with the permission request tool \
for exactly the files you need (read or write); network is never granted. Git data of nested repositories is blocked: git \
status here does not show uncommitted changes inside them.";

/// The approval policy of every folder chat (rule 7)
pub fn granular() -> Value {
    json!({ "granular": { "sandbox_approval": false, "rules": false, "skill_approval": false, "request_permissions": true, "mcp_elicitations": true } })
}

/// A TOML basic string (quotes, backslashes and control characters escaped)
pub(super) fn toml_str(s: &str) -> String {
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

/// Neither read nor written by a command, at any depth, in any case: they configure other agents
const HIDDEN: [&str; 4] = [".claude", ".mcp.json", ".codex", ".agents"];

/// The write-protected names ([`PROTECTED_NAMES`], [`PROTECTED_TREES`]) as they are written on disk: at the top of the
/// folder readable, not writable. Below it they are denied: Codex 0.169.0 takes a glob only with `deny`.
const READ_ONLY: [&str; 8] = ["AGENTS.md", "CLAUDE.md", "CLAUDE.local.md", "AGENTS.override.md", ".envrc", ".vscode", ".github", ".husky"];

/// `name` as a glob that matches it in any case (`ſ` counts as `s`, as in [`fold`](super::fold))
fn any_case(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            's' | 'S' => "{s,S,ſ}".to_owned(),
            c if c.is_ascii_alphabetic() => format!("[{}{}]", c.to_ascii_lowercase(), c.to_ascii_uppercase()),
            c => c.to_string(),
        })
        .collect()
}

/// The profile's `:workspace_roots` table: the chat's folder writable, `.env` files denied, [`HIDDEN`] denied,
/// [`READ_ONLY`] protected, `.git` below the top denied (at the top `:workspace` keeps it read-only). The exact
/// `HIDDEN` entries make Codex follow a link of that name at the top.
///
/// A name below the top is `**[.-0]<name>`, never `**/<name>`: with a `/` after `**`, Codex 0.169.0 forbids removing
/// or renaming every folder the glob can pass through, so no subfolder could be removed or moved. `[.-0]` is `.`, `/`
/// or `0`, so a few more names are kept (`my.AGENTS.md`). This relies on how Codex turns `**` into its sandbox rules:
/// see [`CODEX_VERSION`](crate::codex::CODEX_VERSION).
fn workspace_rules() -> Vec<(String, &'static str)> {
    let mut rules: Vec<(String, &str)> = [(".", "write"), ("**.env", "deny"), ("**.env.*", "deny"), ("**.env.*/**", "deny")].map(|(p, a)| (p.to_owned(), a)).to_vec();
    let both = |at: &str, name: &str| [format!("{at}{}", any_case(name)), format!("{at}{}/**", any_case(name))].map(|p| (p, "deny"));
    let below = "**[.-0]";
    for name in HIDDEN {
        rules.push((name.to_owned(), "deny"));
        rules.extend(both("", name));
        rules.extend(both(below, name));
    }
    for name in READ_ONLY {
        rules.push((name.to_owned(), "read"));
        rules.extend(both(below, name));
    }
    rules.extend(both(below, ".git"));
    rules
}

/// The profile's `filesystem` table as `config/read` must report it (the same entries as [`profile_toml`])
pub(super) fn profile_filesystem(deny: &[PathBuf]) -> serde_json::Map<String, Value> {
    let mut fs = serde_json::Map::new();
    fs.insert(":tmpdir".into(), json!("read"));
    fs.insert(":slash_tmp".into(), json!("read"));
    for d in deny {
        fs.insert(d.to_string_lossy().into_owned(), json!("deny"));
    }
    let roots: serde_json::Map<String, Value> = workspace_rules().into_iter().map(|(path, access)| (path, json!(access))).collect();
    fs.insert(":workspace_roots".into(), roots.into());
    fs
}

/// The `-c` value of the profile: `:workspace` (the chat's folder writable), temp folders read-only, `deny` denied,
/// [`workspace_rules`] in the folder, no network. No `glob_scan_max_depth`: the default reaches deeper (Security, #68).
pub(super) fn profile_toml(deny: &[PathBuf]) -> String {
    let mut fs = vec![r#"":tmpdir"="read""#.to_owned(), r#"":slash_tmp"="read""#.to_owned()];
    fs.extend(deny.iter().map(|p| format!("{}=\"deny\"", toml_str(&p.to_string_lossy()))));
    let roots: Vec<String> = workspace_rules().into_iter().map(|(path, access)| format!("{}=\"{access}\"", toml_str(&path))).collect();
    fs.push(format!("\":workspace_roots\"={{{}}}", roots.join(", ")));
    format!("permissions={{{PROFILE}={{extends=\":workspace\", filesystem={{{}}}, network={{enabled=false}}}}}}", fs.join(", "))
}

/// Command line of a folder process. `mcp`: the user's MCP servers and their configured tools, each forced to ask
/// before every tool call (rule 5; a tool's own `approval_mode` wins over its server's default in Codex 0.169.0).
pub(super) fn folder_args(deny: &[PathBuf], mcp: &Mcp) -> Vec<String> {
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
    settings.extend(NO_SUB_AGENTS.map(String::from));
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
pub(crate) fn env_name(name: &str) -> bool {
    !name.is_empty() && !name.as_bytes()[0].is_ascii_digit() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The environment of a folder process: [`CORE_ENV`] and the variables the user's MCP servers declare (`env_vars`),
/// each only if set here. `get` reads this process's environment.
pub(super) fn folder_env(get: impl Fn(&str) -> Option<String>, declared: &[String]) -> Vec<(String, String)> {
    let mut names: Vec<&str> = CORE_ENV.to_vec();
    names.extend(declared.iter().map(String::as_str).filter(|n| env_name(n)));
    let mut seen = HashSet::new();
    names.into_iter().filter(|n| seen.insert(*n)).filter_map(|n| get(n).map(|v| (n.to_owned(), v))).collect()
}

/// The user's MCP servers a folder process sees, their configured tools, and the environment variables they need
#[derive(Debug, Default, PartialEq)]
pub(super) struct Mcp {
    pub(super) names: Vec<String>,
    /// `(server, tool)` of every `mcp_servers.<server>.tools.<tool>` table
    pub(super) tools: Vec<(String, String)>,
    pub(super) env_vars: Vec<String>,
}

/// A name that can be set from the command line (`-c a.b.c=…` splits on dots)
pub(super) fn plain_key(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The profile as `config/read` reports it must be exactly ours: a profile already in the user's config would merge
/// its own keys in (more writable folders, network)
pub(super) fn profile_ok(profile: &Value, deny: &[PathBuf]) -> bool {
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
pub(super) fn check_folder_config(read: &Value, deny: &[PathBuf], forced: Option<&Mcp>) -> Result<Mcp, CodexError> {
    let config = read["config"].as_object().ok_or(CodexError::Protocol("config/read without a config object"))?;
    let get = |key: &str| config.get(key).unwrap_or(&Value::Null);
    if !get("sandbox_mode").is_null() {
        return Err(CodexError::Unsafe("a Codex config sets sandbox_mode, which turns the folder protection off: remove it to use folder chats"));
    }
    let sww = get("sandbox_workspace_write");
    // `hooks.state` holds trust records from ~/.codex/config.toml (`-c hooks={}` keeps table keys); every hook event
    // key must still be null or empty, and `features.hooks` is still checked `false`.
    let no_hooks = get("hooks").as_object().is_some_and(|h| {
        h.iter().all(|(k, v)| (k == "state" && v.is_object()) || v.is_null() || v.as_array().is_some_and(Vec::is_empty))
    });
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
    if !FEATURES_OFF.iter().all(|f| feature_off(features, f)) || !no_sub_agents(&read["config"]) || features.get(FEATURE_ON) != Some(&json!(true)) {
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
pub(super) fn utc_now() -> String {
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

pub(super) fn folder_initialize_params() -> Value {
    let mut p = initialize_params();
    p["capabilities"] = json!({ "experimentalApi": true }); // thread replies carry activePermissionProfile only then
    p
}

/// `thread/start` of a folder chat: no `sandbox` (it would switch the profile off), the granular policy, a saved chat.
/// `notes`: the owner's saved notes for this chat (S11), after the S10 rules. S28: `tools` (the chat has the three memory tools) declares them
/// with the thread (`dynamicTools`: the experimental API this process already opted into) and `notes` is then the short memory index, with no
/// suggestion line
pub(super) fn thread_start_params(folder: &Path, notes: &str, tools: bool) -> Value {
    let mut p = json!({
        "cwd": folder,
        "approvalPolicy": granular(),
        "approvalsReviewer": "user",
        "ephemeral": false,
        "developerInstructions": crate::memory::instructions(&preamble(!tools), notes),
    });
    if tools {
        // the three tools as Codex's `dynamicTools` lists them (`type: function`, probed on 0.169.0 in a folder process: docs/probes/S28-memory-tools.md)
        p["dynamicTools"] = crate::memory::tools::specs().into_iter().map(|mut t| {
            t["type"] = json!("function");
            t
        }).collect();
    }
    p
}

/// What a folder chat is always told first: the time and the S10 rules
pub fn folder_preamble() -> String {
    preamble(true)
}

fn preamble(suggest: bool) -> String {
    let rules = format!("The current time is {} UTC. {INSTRUCTIONS}", utc_now());
    if suggest { format!("{rules}\n{}", crate::memory::suggest::INSTRUCTION) } else { rules }
}

/// `thread/resume` of a folder chat: the same settings again, no instructions (they are kept from the start)
pub(super) fn thread_resume_params(id: &str, folder: &Path) -> Value {
    json!({ "threadId": id, "cwd": folder, "approvalPolicy": granular(), "approvalsReviewer": "user", "excludeTurns": true })
}

/// A folder thread's reply must show our profile, policy, reviewer and folder
pub(super) fn check_effective(reply: &Value, folder: &Path) -> Result<(), CodexError> {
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

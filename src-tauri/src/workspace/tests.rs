use super::*;
use crate::codex::grant_answer;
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
    assert!(args.contains("-c agents.enabled=false") && args.contains("-c features.multi_agent_v2.max_concurrent_threads_per_session=1"));
    assert!(!args.contains("view_image"), "a folder chat opens pictures, inside the profile's limits");
    assert!(args.contains("approval_policy={granular={sandbox_approval=false, rules=false, skill_approval=false, request_permissions=true, mcp_elicitations=true}}"));
    assert!(args.contains("default_permissions=\"aw_folder\""));
    assert!(args.contains(r#""/Users/a/.ssh"="deny""#) && args.contains(r#""/Users/a/we\"ird"="deny""#));
    assert!(args.contains(r#"":workspace_roots"={"."="write", "**.env"="deny", "**.env.*"="deny", "**.env.*/**"="deny", "#));
    assert!(args.contains("network={enabled=false}"));
    assert!(args.contains("mcp_servers.demo.default_tools_approval_mode=\"prompt\""));
    assert!(args.contains("mcp_servers.demo.tools.echo.approval_mode=\"prompt\""), "a tool's own mode wins over the default");
    assert!(!args.contains("sandbox_mode") && !args.contains("glob_scan_max_depth"), "sandbox_mode would switch the profile off");
    assert_eq!(FEATURES_OFF.len(), FEATURES_OFF.iter().collect::<HashSet<_>>().len(), "no feature twice");
}

/// I88: what configures or instructs other agents is kept from Codex's commands, at any depth and in any case
#[test]
fn i88_the_profile_keeps_agent_files_from_commands() {
    let args = folder_args(&deny(), &Mcp::default()).join(" ");
    for rule in [
        // other agents' settings: neither read nor written
        r#"".claude"="deny""#, r#"".[cC][lL][aA][uU][dD][eE]/**"="deny""#, r#""**[.-0].[cC][lL][aA][uU][dD][eE]"="deny""#,
        r#"".mcp.json"="deny""#, r#""**[.-0].[mM][cC][pP].[jJ]{s,S,ſ}[oO][nN]"="deny""#,
        r#"".codex"="deny""#, r#""**[.-0].[cC][oO][dD][eE][xX]/**"="deny""#, r#""**[.-0].[aA][gG][eE][nN][tT]{s,S,ſ}/**"="deny""#,
        // instruction files and files that run on their own: readable at the top, not writable; denied below
        r#""AGENTS.md"="read""#, r#""CLAUDE.md"="read""#, r#"".github"="read""#,
        r#""**[.-0][aA][gG][eE][nN][tT]{s,S,ſ}.[mM][dD]"="deny""#, r#""**[.-0].[gG][iI][tT][hH][uU][bB]/**"="deny""#,
    ] {
        assert!(args.contains(rule), "missing {rule}");
    }
    let fs = profile_filesystem(&deny());
    let roots = fs[":workspace_roots"].as_object().unwrap();
    for name in PROTECTED_NAMES.iter().chain(&PROTECTED_TREES) {
        assert!(roots.iter().any(|(path, access)| access == "read" && fold(path) == *name), "{name}");
    }
    // a Codex that reports the profile without one of them did not take it
    for rule in [".claude", "AGENTS.md"] {
        let mut config = good_config();
        config["config"]["permissions"][PROFILE]["filesystem"][":workspace_roots"].as_object_mut().unwrap().remove(rule);
        assert!(check_folder_config(&config, &deny(), Some(&forced())).is_err(), "{rule}");
    }
}

/// I88: a permission card cannot open what the profile closed
#[test]
fn i88_no_grant_reaches_claude_settings() {
    let root = Root::new();
    let g = root.guard();
    let p = root.project();
    let check = |name: &str| {
        let path = p.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        g.check_path(path.to_str().unwrap(), Access::Write).map(|_| ())
    };
    for name in [".claude/settings.json", ".Claude/x.json", ".mcp.json", "sub/.MCP.json", "sub/.claude/hooks.sh", ".claude/worktrees/w/.claude/settings.json"] {
        assert_eq!(check(name), Err("protected"), "{name}");
    }
    // a checkout Claude Code keeps there is an ordinary folder
    assert_eq!(check(".claude/worktrees/w/a.rs"), Ok(()));
}

/// What Claude's tools never reach under the home, a Codex command cannot reach either, backups included
#[test]
fn the_codex_deny_list_covers_the_claude_one() {
    let root = Root::new();
    let (home, data) = (root.0.join("home"), root.0.join("data"));
    let claude = crate::runtime::deny_list_for_tests(&home, &data, &data).unwrap();
    let check: Checker = Box::new(|_| Err(FolderRefusal::CannotCheck));
    let codex = Guard::with(check, &home, &data);
    for path in claude.iter().filter(|p| p.starts_with(&home)) {
        assert!(codex.deny().contains(path), "{}", path.display());
    }
    assert!(codex.deny().contains(&home.join(".claude.json.*")), "backups");
    // nor can a permission card open them
    for name in [".claude.json", ".claude.json.backup", ".Claude.json.backup.1"] {
        assert_eq!(root.guard().check_path(home.join(name).to_str().unwrap(), Access::Read).map(|_| ()), Err("protected"), "{name}");
    }
}

/// A repository below the top keeps its `.git` from commands; the chat folder's own stays as `:workspace` has it
#[test]
fn the_profile_denies_git_below_the_top() {
    let fs = profile_filesystem(&deny());
    let roots = fs[":workspace_roots"].as_object().unwrap();
    for rule in ["**[.-0].[gG][iI][tT]", "**[.-0].[gG][iI][tT]/**"] {
        assert_eq!(roots.get(rule), Some(&json!("deny")), "{rule}");
    }
    assert!(!roots.contains_key(".git") && !roots.contains_key(".[gG][iI][tT]"), "{roots:?}");
}

/// A `/` right after `**` makes Codex forbid removing and moving folders (see `workspace_rules`)
#[test]
fn the_profile_has_no_glob_that_stops_folder_moves() {
    assert!(!profile_toml(&deny()).contains("**/"));
}

/// I102: Codex reads a deny path with these as a pattern, so it would not keep that path: no Codex folder chat
#[cfg(unix)]
#[test]
fn i102_a_private_folder_named_like_a_pattern_keeps_codex_out_of_folders() {
    for c in ['[', ']', '*', '?'] {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let real = root.0.join(format!("k{c}1"));
        std::fs::create_dir_all(&real).unwrap();
        std::fs::remove_dir(root.0.join("home/.ssh")).unwrap();
        std::os::unix::fs::symlink(&real, root.0.join("home/.ssh")).unwrap();
        let ws = root.workspace(&fake);
        let refused = ws.new_chat_in(&root.project(), Arc::default(), SHORT, &StartHandle::default(), |_| String::new()).map(drop);
        assert!(matches!(&refused, Err(CodexError::FolderRefused(why)) if why.code() == "private_name"), "{c}: {refused:?}");
        assert!(fake.requests("thread/start").is_empty(), "{c}");
        fake.assert_none_running();
    }
}

/// Codex reads a work folder's path as a pattern too and then shuts the whole folder (seen with 0.169.0): the chat is
/// refused at the start, with the reason
#[test]
fn a_folder_whose_path_reads_as_a_pattern_is_refused_with_the_reason() {
    for c in ['[', ']', '*', '?', '{', '}', '\\'] {
        let (root, fake) = (Root::new(), FolderFake::new("ok"));
        let dir = root.0.join(format!("k{c}1/inner"));
        std::fs::create_dir_all(&dir).unwrap();
        let ws = root.workspace(&fake);
        let refused = ws.new_chat_in(&dir, Arc::default(), SHORT, &StartHandle::default(), |_| String::new()).map(drop);
        assert!(matches!(&refused, Err(CodexError::FolderRefused(why)) if why.code() == "pattern_name"), "{c}: {refused:?}");
        assert!(fake.requests("thread/start").is_empty(), "{c}");
        fake.assert_none_running();
    }
}

/// The real Codex takes the profile and enforces it, offline: `codex sandbox` with a temporary home, no sign-in, no
/// model. Run it before changing `CODEX_VERSION`: `cargo test real_codex_sandbox -- --ignored`.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the real codex of CODEX_VERSION"]
fn real_codex_sandbox_enforces_the_folder_profile() {
    let root = Root::new();
    let (home, ws) = (root.0.join("home"), root.project());
    for dir in ["codex", "tmp"] {
        std::fs::create_dir_all(root.0.join(dir)).unwrap();
    }
    std::fs::write(home.join(".claude.json"), "fake").unwrap();
    std::fs::write(home.join(".claude.json.backup"), "fake").unwrap();
    // A denied home file may be a link into the chat's folder: moving the folders above its target must stay refused
    std::fs::create_dir_all(ws.join("npm")).unwrap();
    std::fs::write(ws.join("npm/npmrc"), "fake").unwrap();
    std::os::unix::fs::symlink(ws.join("npm/npmrc"), home.join(".npmrc")).unwrap();
    let check: Checker = Box::new(|_| Err(FolderRefusal::CannotCheck));
    let profile = profile_toml(Guard::with(check, &home, &root.0.join("data")).deny());
    let chosen = format!("default_permissions=\"{PROFILE}\"");
    let run = |setup: &str, command: &str| {
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(&ws).unwrap();
        let sh = |script: &str| {
            let mut c = std::process::Command::new("/bin/sh");
            c.args(["-ec", script]).current_dir(&ws).env("HOME", &home);
            c
        };
        assert!(sh(setup).output().unwrap().status.success(), "setup: {setup}");
        let out = std::process::Command::new("codex")
            .args(["sandbox", "-c", "check_for_update_on_startup=false", "-c", "analytics.enabled=false", "-P", PROFILE])
            .args(["-c", &profile, "-c", &chosen, "-C", ws.to_str().unwrap(), "--", "/bin/sh", "-c", command])
            .current_dir(&ws)
            .env("HOME", &home)
            .env("CODEX_HOME", root.0.join("codex"))
            .env("TMPDIR", root.0.join("tmp"))
            .output()
            .expect("codex on PATH");
        out.status.success()
    };
    let env = "mkdir -p sub/a sub/.env.d; echo s > .env; echo s > sub/a/.env; echo s > sub/x.env; echo s > sub/.env.d/k";
    let agent = "mkdir -p sub/.claude; echo a > sub/.claude/s; echo a > sub/AGENTS.md";
    let git = "git init -q .; git init -q sub/n";
    let linked = "mkdir npm docs; echo s > npm/npmrc; echo a > docs/rules.md; ln -s docs/rules.md AGENTS.md";
    let at_home = |name: &str| format!("cat '{}'", home.join(name).display());
    let (claude_json, backup) = (at_home(".claude.json"), at_home(".claude.json.backup"));
    for (setup, command) in [
        (env, "cat .env"),
        (env, "cat sub/a/.env"),
        (env, "cat sub/x.env"),
        (env, "mv sub s && cat s/a/.env"),
        (env, "cat sub/.env.d/k"),
        (env, "echo x > sub/.env.d/new"),
        (env, "mv sub s && cat s/.env.d/k"),
        ("mkdir sub", "echo x > sub/new.env"),
        (":", "mkdir .claude"),
        ("mkdir -p sub/a", "mkdir sub/a/.Codex"),
        ("mkdir sub", "echo x > sub/.mcp.json"),
        (":", "echo x > AGENTS.md"),
        ("mkdir -p sub/a", "echo x > sub/a/agents.md"),
        (agent, "cat sub/.claude/s"),
        (agent, "mv sub s && echo x > s/.claude/s"),
        (agent, "echo x >> sub/AGENTS.md"),
        (git, "cat sub/n/.git/HEAD"),
        (git, "echo x > sub/n/.git/hooks/pre-commit"),
        (git, "echo x >> .git/config"),
        (":", claude_json.as_str()),
        (":", backup.as_str()),
        (linked, "cat npm/npmrc"),
        (linked, "mv npm x && cat x/npmrc"),
        (linked, "mv npm x && echo x > x/npmrc"),
        (linked, "mv docs d && mkdir docs && echo x > docs/rules.md"),
    ] {
        assert!(!run(setup, command), "allowed: {command}");
    }
    let file = "mkdir d; echo a > d/f";
    let module = "export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid
        git init -q ../lib; echo l > ../lib/l; git -C ../lib add .; git -C ../lib commit -qm l --allow-empty
        git init -q .; git -c protocol.file.allow=always submodule add -q ../lib mods/m; git commit -qm one";
    for (setup, command) in [
        (":", "echo x > a && cat a"),
        ("mkdir d", "rmdir d"),
        (file, "rm -rf d"),
        ("mkdir d", "mv d e"),
        (file, "mv d e"),
        ("mkdir -p node_modules/p; echo a > node_modules/p/i.js", "rm -rf node_modules"),
        (file, "rm d/f && rmdir d"),
        ("git init -q .; mkdir -p d/u; echo a > d/u/f", "git clean -qfd && [ ! -e d ]"),
        (module, "git status --porcelain && git log --oneline"),
    ] {
        let _ = std::fs::remove_dir_all(root.0.join("lib"));
        assert!(run(setup, command), "refused: {command}");
    }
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
    features.insert("multi_agent_v2".into(), json!({ "enabled": false, "max_concurrent_threads_per_session": 1 }));
    json!({
        "config": {
            "approval_policy": granular(), "approvals_reviewer": "user", "web_search": "cached", "project_doc_max_bytes": 0,
            "allow_symlinked_codex_home": false, "shell_environment_policy": { "inherit": "core" }, "default_permissions": PROFILE,
            "allow_login_shell": false, "notify": [], "hooks": { "PreToolUse": [], "Stop": [] }, "check_for_update_on_startup": false,
            "history": { "persistence": "none", "max_bytes": null },
            "permissions": { PROFILE: { "description": null, "extends": ":workspace", "workspace_roots": null, "filesystem": fs, "network": network } },
            "sandbox_workspace_write": { "network_access": false, "writable_roots": [], "exclude_slash_tmp": true, "exclude_tmpdir_env_var": true },
            "features": features, "agents": { "enabled": false },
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
        ("sub-agents on", Box::new(|c| c["config"]["features"]["multi_agent_v2"]["enabled"] = json!(true))),
        ("room for a sub-agent", Box::new(|c| c["config"]["features"]["multi_agent_v2"]["max_concurrent_threads_per_session"] = json!(2))),
        ("no thread limit", Box::new(|c| c["config"]["features"]["multi_agent_v2"] = json!(false))),
        ("sub-agent tools on", Box::new(|c| c["config"]["agents"]["enabled"] = json!(true))),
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
        ("the profile's folder writable for .env", Box::new(|c| c["config"]["permissions"][PROFILE]["filesystem"][":workspace_roots"]["**.env"] = json!("write"))),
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
        ("a non-state hook object", Box::new(|c| c["config"]["hooks"]["Stop"] = json!({ "enabled": true }))),
        ("a hook array under state", Box::new(|c| c["config"]["hooks"]["state"] = json!([{ "command": "x" }]))),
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
fn hooks_state_trust_records_are_allowed_while_events_still_fail() {
    let mut c = good_config();
    c["config"]["hooks"]["state"] = json!({
        "/u/.codex/hooks.json:stop:0:0": { "enabled": true, "trusted_hash": "deadbeef" }
    });
    assert!(check_folder_config(&c, &deny(), Some(&forced())).is_ok());

    c["config"]["hooks"]["PreToolUse"] = json!([{ "command": "x" }]);
    assert!(matches!(check_folder_config(&c, &deny(), Some(&forced())), Err(CodexError::Unsafe(_))));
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
    let start = thread_start_params(Path::new("/tmp/x"), "", false);
    assert_fits(&start, &schema("v2/ThreadStartParams.json"));
    assert!(start.get("sandbox").is_none());
    // S28: with the memory tools only `dynamicTools` is added (no schema lists it: it is the experimental API, probed on 0.169.0), the
    // instructions have no suggestion line, and nothing else changes
    let with = thread_start_params(Path::new("/tmp/x"), "# index", true);
    let mut rest = with.clone();
    let tools = rest.as_object_mut().unwrap().remove("dynamicTools").unwrap();
    assert_eq!(tools.as_array().unwrap().iter().map(|t| (t["type"].as_str().unwrap(), t["name"].as_str().unwrap())).collect::<Vec<_>>(), [("function", "memory_read"), ("function", "memory_search"), ("function", "memory_save")]);
    assert_eq!(rest.as_object().unwrap().keys().collect::<Vec<_>>(), start.as_object().unwrap().keys().collect::<Vec<_>>());
    let (plain, tooled) = (start["developerInstructions"].as_str().unwrap(), with["developerInstructions"].as_str().unwrap());
    assert!(plain.contains(crate::memory::suggest::INSTRUCTION) && !tooled.contains(crate::memory::suggest::INSTRUCTION) && tooled.contains("# index"));
    assert_eq!((rest["cwd"].clone(), rest["approvalPolicy"].clone(), rest["ephemeral"].clone()), (start["cwd"].clone(), start["approvalPolicy"].clone(), start["ephemeral"].clone()));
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
    assert_eq!(twice.deny().len(), HOME_DENY.len() + 1, "no entry twice"); // and the backups glob
}

/// S15 PR 1d: the filter's own answers, as they were before it took typed requests (it read Codex's JSON itself). Kept
/// here so every test below proves the typed filter and the parsing give the same answer as the old one.
mod legacy {
    use super::*;

    pub fn sort(g: &Guard, permissions: &Value) -> (Vec<Grant>, Vec<Refused>) {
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
            match g.check_path(raw, access) {
                Ok(grant) if !out.contains(&grant) => out.push(grant),
                Ok(_) => {}
                Err(why) => Refused::add(&mut refused, raw, access, why),
            }
        }
        (out, refused)
    }

    pub fn refused_patch(g: &Guard, changes: &Value) -> Vec<Refused> {
        let mut refused = vec![];
        for change in changes.as_array().into_iter().flatten() {
            for raw in [&change["path"], &change["kind"]["move_path"]].into_iter().filter_map(Value::as_str) {
                if let Err(why) = g.check_path(raw, Access::Write) {
                    Refused::add(&mut refused, raw, Access::Write, why);
                }
            }
        }
        refused
    }

    pub fn patch(g: &Guard, changes: &Value) -> Option<Vec<PathBuf>> {
        let changes = changes.as_array().filter(|c| !c.is_empty())?;
        let mut out: Vec<PathBuf> = vec![];
        let mut add = |raw: &Value| -> Option<()> {
            let path = g.path(raw.as_str()?, Access::Write)?.path;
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
}

/// The grants of Codex's `permissions`, through the typed filter, checked equal to the old one
fn grants_json(g: &Guard, permissions: &Value) -> Vec<Grant> {
    let (grants, refused) = g.sort(&crate::codex::permissions_of(permissions));
    assert_eq!((grants.clone(), refused), legacy::sort(g, permissions), "{permissions}");
    assert_eq!(grants, g.grants(&crate::codex::permissions_of(permissions)));
    grants
}

/// The paths of Codex's `changes`, through the typed filter, checked equal to the old one (also the refused ones)
fn patch_json(g: &Guard, changes: &Value) -> Option<Vec<PathBuf>> {
    let typed = crate::codex::changes_of(changes);
    assert_eq!(g.refused_patch(&typed), legacy::refused_patch(g, changes), "{changes}");
    let paths = g.patch(&typed);
    assert_eq!(paths, legacy::patch(g, changes), "{changes}");
    paths
}

/// Odd shapes, one by one: every one answers as the old filter did (fail closed: no path is granted that was not)
#[test]
fn the_typed_filter_answers_as_the_json_one_did_on_odd_requests() {
    let root = Root::new();
    let g = root.guard();
    let (a, env) = (root.project().join("a.txt"), root.project().join(".env"));
    let (a, env) = (json!(a), json!(env));
    let entry = |path: Value, access: Value| json!({ "path": { "type": "path", "path": path }, "access": access });
    for permissions in [
        json!(null),
        json!([]),
        json!({ "fileSystem": null }),
        json!({ "fileSystem": { "entries": "x" } }),
        json!({ "fileSystem": { "entries": [null, 7, "a", [], {}] } }),
        json!({ "fileSystem": { "entries": [entry(a.clone(), json!("read")), entry(a.clone(), json!("write")), entry(a.clone(), json!("read"))] } }),
        json!({ "fileSystem": { "entries": [entry(a.clone(), json!("READ")), entry(a.clone(), json!(null)), entry(a.clone(), json!(1)), entry(env.clone(), json!("write"))] } }),
        json!({ "fileSystem": { "entries": [entry(json!(5), json!("read")), entry(json!(null), json!("read")), entry(json!({}), json!("read"))] } }),
        json!({ "fileSystem": { "entries": [{ "path": { "type": "Path", "path": a }, "access": "read" }, { "path": { "path": a }, "access": "read" }, { "path": a, "access": "read" }] } }),
        json!({ "fileSystem": { "entries": [entry(json!(""), json!("read")), entry(json!("/"), json!("write")), entry(json!("x\u{1b}[31m"), json!("write"))] } }),
    ] {
        grants_json(&g, &permissions);
    }
    let kind = |t: Value, to: Value| json!({ "type": t, "move_path": to });
    for changes in [
        json!(null),
        json!({}),
        json!("a"),
        json!([]),
        json!([null]),
        json!([{}]),
        json!([{ "path": a }]),
        json!([{ "path": 3, "kind": { "type": "add" } }]),
        json!([{ "path": a, "kind": kind(json!("add"), json!(env)) }]),
        json!([{ "path": a, "kind": kind(json!("delete"), json!(7)) }]),
        json!([{ "path": a, "kind": kind(json!("update"), json!(7)) }]),
        json!([{ "path": a, "kind": kind(json!("update"), json!(null)) }]),
        json!([{ "path": a, "kind": kind(json!("update"), json!(env)) }]),
        json!([{ "path": a, "kind": kind(json!("update"), json!([])) }]),
        json!([{ "path": a, "kind": kind(json!("update"), json!({})) }]),
        json!([{ "path": a, "kind": kind(json!(5), json!(null)) }]),
        json!([{ "path": a, "kind": kind(json!("Add"), json!(null)) }]),
        json!([{ "path": a, "kind": { "type": "add" }, "diff": 4 }, { "path": a, "kind": { "type": "delete" } }]),
        json!([{ "path": a, "kind": { "type": "add" } }, { "path": env, "kind": { "type": "add" } }]),
        json!([{ "path": env, "kind": { "type": "add" } }, { "path": env, "kind": kind(json!("update"), json!("/etc/hosts")) }]),
    ] {
        patch_json(&g, &changes);
    }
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
    let grants = grants_json(&g, &request);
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
    assert!(grants_json(&g, &json!({ "fileSystem": { "write": [file] } })).is_empty(), "the legacy lists alone grant nothing");
}

#[test]
fn a_patch_passes_only_when_every_path_does() {
    let root = Root::new();
    let g = root.guard();
    let (a, b) = (root.project().join("a.rs"), root.project().join(".env"));
    let add = json!({ "type": "add" });
    assert_eq!(patch_json(&g, &json!([{ "path": a, "kind": add }])), Some(vec![a.clone()]));
    assert_eq!(patch_json(&g, &json!([{ "path": a, "kind": add }, { "path": b, "kind": add }])), None);
    assert_eq!(patch_json(&g, &json!([])), None);
    assert_eq!(patch_json(&g, &json!(null)), None);
    // Security #75: an update that moves the file is checked (and shown) at its target too
    let moved = root.project().join("b.rs");
    let to = |target: &Value| json!([{ "path": a, "kind": { "type": "update", "move_path": target } }]);
    assert_eq!(patch_json(&g, &to(&json!(moved))), Some(vec![a.clone(), moved.clone()]));
    assert_eq!(patch_json(&g, &to(&json!(a))), Some(vec![a.clone()]), "the same path once");
    assert_eq!(patch_json(&g, &to(&Value::Null)), Some(vec![a.clone()]));
    for refused in [
        json!(b),
        json!(root.project().join(".git/hooks/pre-commit")),
        json!(root.0.join("home/.ssh/authorized_keys")),
        json!("/etc/hosts"),
        json!("relative.rs"),
        json!(7),
    ] {
        assert_eq!(patch_json(&g, &to(&refused)), None, "{refused}");
    }
    // only the kinds Codex 0.169.0 sends
    for kind in [json!(null), json!({}), json!({ "type": "rename", "move_path": moved }), json!("add")] {
        assert_eq!(patch_json(&g, &json!([{ "path": a, "kind": kind }])), None, "{kind}");
    }
    assert!(g.still_writable(&[a.clone(), moved.clone()]) && !g.still_writable(&[a.clone(), b.clone()]));
}

// ---- activity ----

#[test]
fn escapes_and_control_characters_are_removed() {
    assert_eq!(plain("\u{1b}[31mred\u{1b}[0m ok\u{7}\r\n\u{1b}]8;;https://x\u{1b}\\link\u{1b}]8;;\u{7}\ttab\u{9b}2Jz"), "red ok\nlink\ttabz");
    assert_eq!(plain("a\u{202E}fdp.exe\u{202C}\u{2066}b\u{2069}\u{200F}c\u{61C}ไทย 👍🏽"), "afdp.exebcไทย 👍🏽", "bidirectional controls go");
    // invisible format characters go (Security L1 #293); a zero-width joiner between two emoji stays
    assert_eq!(plain("a\u{200B}b\u{200C}c\u{2060}d\u{FEFF}e\u{E0041}\u{E007F}f"), "abcdef");
    assert_eq!(plain("👩\u{200D}❤\u{FE0F}\u{200D}👨 x\u{200D}y 👍\u{200D}"), "👩\u{200D}❤\u{FE0F}\u{200D}👨 xy 👍");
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
    // the test binary runs other tests in this same process, and their commands are sandboxed children of it too: end only the groups
    // this test started (what `kill_command_groups` does with the list `command_groups` gives), never a command of another test
    let mine: Vec<libc::pid_t> = groups.into_iter().filter(|g| [group, entering, helper.id() as libc::pid_t].contains(g)).collect();
    assert_eq!(mine.len(), 2, "{mine:?}");
    end_groups(&mine);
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

// ---- the record (a view of the chat index: the file's own tests are in `store/tests.rs`) ----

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
    assert_eq!((mode("data/chat-index"), mode("data/chat-index/chats.json")), (0o700, 0o600));
    r.remove(b).unwrap();
    assert_eq!(r.folder_of(b).unwrap(), None);
    assert!(std::fs::read_dir(root.0.join("data/chat-index")).unwrap().count() == 1, "no temp file left");
    // the app data folder may not exist yet
    let fresh = FolderRecord::at(&root.0.join("new/data"));
    fresh.add(a, &root.project()).unwrap();
    assert_eq!(fresh.chats().unwrap().len(), 1);
}

/// A text chat is in the index too, but it is no folder chat: the record never lists it, finds it, or changes it
#[test]
fn the_record_sees_only_folder_chats_of_the_index() {
    let root = Root::new();
    let r = FolderRecord::at(&root.0.join("data"));
    let (text, folder) = ("01a23c62-33c1-7d61-99f5-20e3981d2012", "01a23c62-33c1-7d61-99f5-20e3981d2013");
    r.index().put(crate::store::Entry::codex_text(text)).unwrap();
    r.add(folder, &root.project()).unwrap();
    assert_eq!(r.chats().unwrap().len(), 1);
    assert_eq!(r.owned().unwrap().len(), 1);
    assert_eq!(r.location(text).unwrap(), None);
    assert_eq!(r.folder_of(text).unwrap(), None);
    assert_eq!(r.location(folder).unwrap(), Some((root.project(), false)));
    r.change_after(folder, Some(true), || Ok(())).unwrap();
    assert_eq!(r.chats().unwrap(), vec![]);
    assert_eq!(r.location(folder).unwrap(), Some((root.project(), true)));
    assert_eq!(r.index().all().unwrap().len(), 2, "the text chat stayed");
    // the view never removes or changes a text chat (decided under the index's lock), whatever calls it
    let before = std::fs::read(root.0.join("data/chat-index/chats.json")).unwrap();
    assert_eq!(r.remove(text), Err(CodexError::NotOurs));
    assert_eq!(r.change_after(text, Some(true), || panic!("Codex must not be asked about a chat that is not a folder chat")), Err(CodexError::NotOurs));
    assert_eq!(r.change_after(text, None, || panic!("never")), Err(CodexError::NotOurs));
    assert_eq!(std::fs::read(root.0.join("data/chat-index/chats.json")).unwrap(), before, "the file is as it was");
    assert_eq!(r.remove("01a23c62-33c1-7d61-99f5-20e3981d2099"), Ok(()), "a chat that is not there: nothing to do");
    r.remove(folder).unwrap();
    assert_eq!(r.index().all().unwrap().len(), 1);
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
    let chat = new_chat(&root.workspace(&fake), &root).unwrap();
    assert_eq!(fake.start_count(), 2);
    // account/read (~1.4 s) is off the critical path at startup and runs once via check_account / before a turn
    assert_eq!((fake.requests("initialize").len(), fake.requests("account/read").len()), (2, 0));
    crate::engine::Session::check_account(&*chat.conversation, std::time::Instant::now() + SHORT).unwrap();
    assert_eq!(fake.requests("account/read").len(), 1);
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

/// A stand-in for a folder process: a `/bin/sh` that starts `sandboxed` commands (each in its own process group and in
/// a Seatbelt sandbox, as Codex runs them; the first has a background member too) and `helpers` children outside the
/// sandbox (as MCP servers run), then waits. Its children are only the ones this test makes, so `kill_command_groups`
/// can be called on it directly, without reaching a command of another test in this same process.
#[cfg(target_os = "macos")]
struct FakeFolderProcess(std::process::Child);

#[cfg(target_os = "macos")]
impl FakeFolderProcess {
    fn start(sandboxed: usize, helpers: usize) -> Self {
        use std::os::unix::process::CommandExt;
        const IN_SANDBOX: &str = "/usr/bin/sandbox-exec -p '(version 1)(allow default)'";
        // `set -m`: each background job leads its own process group, as every command of Codex does
        let mut script = String::from("set -m;");
        for i in 0..sandboxed {
            script += &if i == 0 { format!("{IN_SANDBOX} /bin/sh -c 'sleep 30 & sleep 30' &") } else { format!("{IN_SANDBOX} /bin/sleep 30 &") };
        }
        script += &"/bin/sleep 30 &".repeat(helpers);
        script += "wait";
        let child = std::process::Command::new("/bin/sh").args(["-c", &script]).process_group(0).stderr(std::process::Stdio::null()).spawn().unwrap();
        let parent = Self(child);
        // every child is its own group leader, and the sandboxed ones are in the sandbox (sandbox-exec enters it within a few ms)
        let ready = || {
            let kids = children(parent.id());
            kids.len() == sandboxed + helpers
                && kids.iter().all(|&k| unsafe { libc::getpgid(k) } == k)
                && kids.iter().filter(|&&k| sandboxed_group(k)).count() == sandboxed
                // and the first command's shell has started its background member, which can come later than the sandbox
                && (sandboxed == 0 || kids.iter().any(|&k| sandboxed_group(k) && group_members(k).len() >= 2))
        };
        let until = Instant::now() + Duration::from_secs(10);
        while !ready() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(ready(), "the fake folder process did not start its commands: {:?}", children(parent.id()));
        parent
    }

    fn id(&self) -> u32 {
        self.0.id()
    }

    /// The process groups of its children that run in the sandbox, and those that do not
    fn groups(&self) -> (Vec<libc::pid_t>, Vec<libc::pid_t>) {
        children(self.id()).into_iter().partition(|&k| sandboxed_group(k))
    }
}

#[cfg(target_os = "macos")]
impl Drop for FakeFolderProcess {
    fn drop(&mut self) {
        // also when an assert failed: no sleep outlives the test
        for kid in children(self.id()) {
            // SAFETY: a group of this test's own child process.
            unsafe { libc::kill(-kid, libc::SIGKILL) };
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `kill_command_groups(parent)` ends every command (the whole group, background members too) that folder process
/// `parent` runs in the sandbox. It leaves alone the parent itself, its children outside the sandbox, and the commands
/// of any other folder process.
#[cfg(target_os = "macos")] // Seatbelt (sandbox-exec, sandbox_check)
#[test]
fn kill_command_groups_ends_every_command_of_that_folder_process_and_nothing_else() {
    let (this, other) = (FakeFolderProcess::start(2, 1), FakeFolderProcess::start(1, 0));
    let (commands, helpers) = this.groups();
    let (others, _) = other.groups();
    assert_eq!((commands.len(), helpers.len(), others.len()), (2, 1, 1));
    let members = |g: libc::pid_t| group_members(g).len();
    assert!(members(commands[0]) + members(commands[1]) >= 3, "one command has a background member too");

    kill_command_groups(this.id());

    for &g in &commands {
        assert!(!group_alive(g), "command group {g} is gone, background members too");
    }
    assert!(group_alive(helpers[0]), "a child outside the sandbox is left alone");
    assert!(group_alive(others[0]), "the command of another folder process is left alone");
    // SAFETY: signal 0 checks that the process exists.
    assert_eq!(unsafe { libc::kill(this.id() as libc::pid_t, 0) }, 0, "the folder process itself is not killed");
}

/// Stop with nothing to end does nothing: no commands, no such process, and the ids that must never be listed
#[cfg(target_os = "macos")] // Seatbelt (sandbox-exec, sandbox_check)
#[test]
fn kill_command_groups_with_no_command_to_end_does_nothing() {
    let helper_only = FakeFolderProcess::start(0, 2);
    let (none, helpers) = helper_only.groups();
    assert_eq!((none.len(), helpers.len()), (0, 2));
    kill_command_groups(helper_only.id());
    assert!(helpers.iter().all(|&g| group_alive(g)), "children outside the sandbox are left alone");
    // a process id that does not fit, and 0 (the kernel's children): nothing is listed, so nothing is signalled
    for parent in [u32::MAX, 0] {
        assert!(command_groups(parent).is_empty(), "{parent}");
        kill_command_groups(parent);
    }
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

/// S18 B3: the vault, `access.json` and the transcripts live in the app data, which no work folder or granted path can reach
#[test]
fn the_vault_and_its_access_file_cannot_be_granted_to_codex() {
    let root = Root::new();
    let g = root.guard();
    let data = root.0.join("data");
    for file in ["notes/n_a.md", "notes/area/n_b.md", "access.json", "transcripts/t.jsonl"] {
        let path = data.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
        for access in [Access::Read, Access::Write] {
            assert!(g.path(path.to_str().unwrap(), access).is_none(), "{file}");
            assert!(g.check_path(path.to_str().unwrap(), access).is_err(), "{file}");
        }
    }
}

/// S26 I10: the owner's `~/.claude/CLAUDE.md` reaches Claude through the app, so a Codex folder chat must not be
/// granted it to read or write (`.claude` is in the profile's deny list and never granted)
#[test]
fn s26_a_codex_folder_chat_is_never_granted_the_owners_claude_md() {
    let t = Root::new();
    let g = t.guard();
    let home = t.0.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::write(home.join(".claude/CLAUDE.md"), "owner").unwrap();
    assert!(g.deny().contains(&real_path(&home.join(".claude"))));
    let raw = home.join(".claude/CLAUDE.md");
    let raw = raw.to_str().unwrap();
    for access in [Access::Read, Access::Write] {
        assert_eq!(g.path(raw, access), None, "{access:?}");
        assert!(g.check_path(raw, access).is_err(), "{access:?}");
    }
    let other = home.join(".claude/new.md");
    assert_eq!(g.path(other.to_str().unwrap(), Access::Write), None);
}

// ---- S28 PR 3b: the memory tools in a Codex folder chat (0 real calls: the fake plays the model, "memory script") ----

/// The two memory stores and the chat index of a test root, linked to `ws` the way `Chats::with_model_memory` does
struct Memories {
    owner: Arc<crate::memory::Memory>,
    model: Arc<crate::memory::Memory>,
}

fn with_memory(ws: &Workspace, root: &Root) -> Memories {
    let data = root.0.join("data");
    let m = Memories { owner: Arc::new(crate::memory::Memory::at(&data)), model: Arc::new(crate::memory::Memory::model_at(&data)) };
    ws.set_memory(m.owner.clone(), m.model.clone());
    m
}

fn tool_call(id: u64, call: &str, tool: &str, args: Value) -> Value {
    json!({ "id": id, "method": "item/tool/call", "params": { "arguments": args, "callId": call, "namespace": null, "threadId": "$THREAD", "tool": tool, "turnId": "$TURN" } })
}

fn item_event(method: &str, item: Value) -> Value {
    json!({ "method": method, "params": { "threadId": "$THREAD", "turnId": "$TURN", "item": item } })
}

/// A turn of `chat` in which the fake sends `steps`; the app's answers to the requests among them, by request id
fn memory_turn(fake: &FolderFake, chat: &FolderChat, steps: Vec<Value>) -> std::collections::HashMap<u64, Value> {
    fake.script(&Value::Array(steps));
    let turn = chat.conversation.turns().begin(1, SHORT).unwrap();
    chat.conversation.run_with(&turn, "memory script", |_| {}, |_| {}).unwrap();
    drop(turn);
    fake.replies().into_iter().map(|r| (r["id"].as_u64().unwrap(), r)).collect()
}

/// `(success, text)` of an answer that is a result; `None` for a JSON-RPC error
fn tool_result(reply: &Value) -> Option<(bool, String)> {
    let r = reply.get("result")?;
    assert_eq!(r["contentItems"].as_array().map(Vec::len), Some(1), "{reply}");
    assert_eq!(r["contentItems"][0]["type"], "inputText");
    Some((r["success"].as_bool().unwrap(), r["contentItems"][0]["text"].as_str().unwrap().to_owned()))
}

fn is_error(reply: &Value) -> bool {
    reply.get("error").is_some() && reply.get("result").is_none()
}

fn folder_notes(m: &Memories, root: &Root) -> Vec<crate::memory::Note> {
    m.model.list(&crate::memory::Scope::Folder(root.project())).unwrap().notes
}

#[test]
fn s28_a_folder_chat_declares_the_tools_with_its_thread_and_is_recorded_clean_and_with_no_link_nothing_changes() {
    // no link (the switch off): nothing of the tools, and the old suggestion line
    let (root, fake) = (Root::new(), FolderFake::new("ok"));
    let ws = root.workspace(&fake);
    let plain = new_chat(&ws, &root).unwrap();
    let start = fake.request("thread/start");
    assert!(start.get("dynamicTools").is_none());
    assert!(start["developerInstructions"].as_str().unwrap().contains(crate::memory::suggest::INSTRUCTION));
    let row = ws.record().index().get(plain.conversation.thread_id()).unwrap().unwrap();
    assert_eq!(row.tainted, None, "a record with no flag: no tools when it is opened again");
    drop(plain);
    // linked: the three tools, the index in place of the notes, no suggestion line, the experimental API the folder process already asks for
    let (root, fake) = (Root::new(), FolderFake::new("ok"));
    let ws = root.workspace(&fake);
    let m = with_memory(&ws, &root);
    m.owner.add(&crate::memory::Scope::All, "owner note PELICAN").unwrap();
    let chat = new_chat(&ws, &root).unwrap();
    assert_eq!(fake.request("initialize")["capabilities"]["experimentalApi"], true);
    let start = fake.request("thread/start");
    let tools = start["dynamicTools"].as_array().unwrap();
    assert_eq!(tools.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), crate::memory::tools::NAMES);
    assert!(tools.iter().all(|t| t["type"] == "function" && t["inputSchema"]["additionalProperties"] == false));
    let told = start["developerInstructions"].as_str().unwrap();
    assert!(told.contains("PELICAN") && !told.contains(crate::memory::suggest::INSTRUCTION), "{told}");
    // the folder settings are the same: granular approvals, no sandbox field, our own cwd
    assert_eq!((start["approvalPolicy"].clone(), start["cwd"].clone()), (granular(), json!(root.project())));
    assert!(start.get("sandbox").is_none());
    assert_eq!(ws.record().index().get(chat.conversation.thread_id()).unwrap().unwrap().tainted, Some(false));
}

#[test]
fn s28_a_clean_folder_chat_saves_to_its_folder_with_no_card_and_all_chats_is_a_card_with_nothing_saved() {
    let (root, fake) = (Root::new(), FolderFake::new("ok"));
    let ws = root.workspace(&fake);
    let m = with_memory(&ws, &root);
    let chat = new_chat(&ws, &root).unwrap();
    let got = memory_turn(&fake, &chat, vec![
        tool_call(901, "c1", "memory_save", json!({ "text": "uses pnpm" })),
        tool_call(902, "c2", "memory_save", json!({ "text": "prefers tabs", "all_chats": true })),
        tool_call(903, "c3", "memory_search", json!({ "query": "pnpm" })),
    ]);
    let (success, text) = tool_result(&got[&901]).expect("answered");
    assert!(success, "{text}");
    let notes = folder_notes(&m, &root);
    assert_eq!(notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["uses pnpm"]);
    let by = notes[0].by.as_ref().unwrap();
    assert_eq!((by.engine.as_str(), by.chat_id.as_str(), by.outside), ("codex", chat.conversation.thread_id(), false));
    let (success, text) = tool_result(&got[&902]).unwrap();
    assert!(success && text.contains("proposed"), "{text}");
    assert_eq!(chat.conversation.turns().memory().unwrap().chat().take_proposals(), ["prefers tabs"]);
    assert!(m.model.list(&crate::memory::Scope::All).unwrap().notes.is_empty() && m.owner.list(&crate::memory::Scope::All).unwrap().notes.is_empty());
    assert!(tool_result(&got[&903]).unwrap().0 && tool_result(&got[&903]).unwrap().1.contains("pnpm"));
    // an owner note that is not in this folder is never in the folder's own store
    assert!(!notes.iter().any(|n| n.by.is_none()));
}

#[test]
fn s28_g1_g3_g7_a_wrong_thread_turn_tool_or_namespace_and_a_used_call_id_are_json_rpc_errors_that_never_reach_the_store() {
    let (root, fake) = (Root::new(), FolderFake::new("ok"));
    let ws = root.workspace(&fake);
    let m = with_memory(&ws, &root);
    let chat = new_chat(&ws, &root).unwrap();
    let mut other = tool_call(902, "c2", "memory_save", json!({ "text": "x" }));
    other["params"]["threadId"] = json!("01a23c62-33c1-7d61-99f5-20e3981d2012");
    let mut turn = tool_call(903, "c3", "memory_save", json!({ "text": "x" }));
    turn["params"]["turnId"] = json!("another-turn");
    let mut namespace = tool_call(904, "c4", "memory_save", json!({ "text": "x" }));
    namespace["params"]["namespace"] = json!("mcp__thoth");
    let got = memory_turn(&fake, &chat, vec![
        other,
        turn,
        tool_call(906, "c6", "memory_delete", json!({})),
        tool_call(907, "c7", "request_user_input", json!({})),
        namespace,
        tool_call(908, "same", "memory_save", json!({ "text": "once" })),
        tool_call(909, "same", "memory_save", json!({ "text": "twice" })),
    ]);
    for id in [902, 903, 904, 906, 907, 909] {
        assert!(is_error(&got[&id]), "{id}: {}", got[&id]);
    }
    assert!(tool_result(&got[&908]).unwrap().0);
    assert_eq!(folder_notes(&m, &root).iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["once"], "only the one good call reached the store");
    let got = memory_turn(&fake, &chat, vec![tool_call(910, "same", "memory_search", json!({ "query": "once" }))]);
    assert!(is_error(&got[&910]), "a later turn: the call id is still used");
}

#[test]
fn s28_g4_g6_a_call_with_arguments_the_tool_does_not_take_gets_a_fixed_text_that_never_repeats_the_model() {
    let (root, fake) = (Root::new(), FolderFake::new("ok"));
    let ws = root.workspace(&fake);
    let m = with_memory(&ws, &root);
    let chat = new_chat(&ws, &root).unwrap();
    let got = memory_turn(&fake, &chat, vec![
        tool_call(901, "c1", "memory_search", json!({ "query": "x", "extra": "SWIFT" })),
        tool_call(902, "c2", "memory_save", json!({ "text": "ROBIN", "path": "/etc/passwd" })),
        tool_call(903, "c3", "memory_save", json!({ "text": "x".repeat(501) })),
    ]);
    for id in [901, 902, 903] {
        let (success, text) = tool_result(&got[&id]).unwrap_or_else(|| panic!("{id}: {}", got[&id]));
        assert!(!success && !text.contains("SWIFT") && !text.contains("ROBIN") && !text.contains("xxxxx"), "{id}: {text}");
    }
    assert!(folder_notes(&m, &root).is_empty());
}

#[test]
fn s28_g5_an_item_that_is_not_the_chats_own_talk_or_our_tools_taints_the_chat_and_its_row_and_a_save_goes_to_the_folder_with_the_tag() {
    let items = [
        json!({ "type": "commandExecution", "id": "i", "command": "ls", "cwd": "/", "status": "inProgress" }),
        json!({ "type": "fileChange", "id": "i", "status": "inProgress", "changes": [] }),
        json!({ "type": "mcpToolCall", "id": "i", "server": "demo", "tool": "echo" }),
        json!({ "type": "webSearch", "id": "i", "query": "q" }),
        json!({ "type": "imageView", "id": "i", "path": "/tmp/x.png" }),
        json!({ "type": "somethingCodexAddsLater", "id": "i" }),
        json!({ "type": "dynamicToolCall", "id": "i", "tool": "request_user_input", "namespace": null }),
        json!({ "type": "dynamicToolCall", "id": "i", "tool": "memory_save", "namespace": "other" }),
    ];
    for item in items {
        for method in ["item/started", "item/completed"] {
            let (root, fake) = (Root::new(), FolderFake::new("ok"));
            let ws = root.workspace(&fake);
            let m = with_memory(&ws, &root);
            let chat = new_chat(&ws, &root).unwrap();
            let got = memory_turn(&fake, &chat, vec![item_event(method, item.clone()), tool_call(901, "c1", "memory_save", json!({ "text": "from outside", "all_chats": true }))]);
            let (success, text) = tool_result(&got[&901]).unwrap();
            assert!(success, "{item} {method}: {text}");
            assert!(chat.conversation.turns().memory().unwrap().chat().take_proposals().is_empty(), "{item}: a tainted chat gets no All card");
            let notes = folder_notes(&m, &root);
            assert_eq!(notes.len(), 1, "{item} {method}: saved to the folder");
            assert!(notes[0].by.as_ref().unwrap().outside, "{item} {method}: with the from-file/web tag");
            assert!(m.model.list(&crate::memory::Scope::All).unwrap().notes.is_empty());
            assert_eq!(ws.record().index().get(chat.conversation.thread_id()).unwrap().unwrap().tainted, Some(true), "{item} {method}: the row says so");
        }
    }
    // the chat's own talk and our own three tools do not
    let (root, fake) = (Root::new(), FolderFake::new("ok"));
    let ws = root.workspace(&fake);
    let m = with_memory(&ws, &root);
    let chat = new_chat(&ws, &root).unwrap();
    let got = memory_turn(&fake, &chat, vec![
        item_event("item/started", json!({ "type": "reasoning", "id": "r" })),
        item_event("item/completed", json!({ "type": "agentMessage", "id": "m", "text": "hi" })),
        item_event("item/completed", json!({ "type": "dynamicToolCall", "id": "d", "tool": "memory_search", "namespace": null, "arguments": {}, "success": true })),
        tool_call(990, "c1", "memory_save", json!({ "text": "clean" })),
    ]);
    assert!(tool_result(&got[&990]).unwrap().0);
    assert!(!folder_notes(&m, &root)[0].by.as_ref().unwrap().outside);
    assert_eq!(ws.record().index().get(chat.conversation.thread_id()).unwrap().unwrap().tainted, Some(false));
}

#[test]
fn s28_a_reopened_folder_chat_has_its_tools_as_its_record_says_and_one_with_no_flag_has_none() {
    let (root, fake) = (Root::new(), FolderFake::new("ok"));
    let ws = root.workspace(&fake);
    let m = with_memory(&ws, &root);
    let (clean, tainted, flagless) = (new_chat(&ws, &root).unwrap(), new_chat(&ws, &root).unwrap(), new_chat(&ws, &root).unwrap());
    let ids: Vec<String> = [&clean, &tainted, &flagless].iter().map(|c| c.conversation.thread_id().to_owned()).collect();
    ws.record().index().set_tainted(crate::engine::EngineId::Codex, &ids[1]).unwrap();
    // a record with no flag (made before the tools, or with the switch off): no tools
    ws.record().index().put(crate::store::Entry::codex_folder(&ids[2], &root.project())).unwrap();
    drop((clean, tainted, flagless));
    let reopen = |id: &str| ws.open_chat(id, Arc::default(), SHORT, &StartHandle::default()).unwrap().0;
    let chat = reopen(&ids[0]);
    assert!(fake.request("thread/resume").get("dynamicTools").is_none(), "Codex keeps the tools with the thread");
    let got = memory_turn(&fake, &chat, vec![tool_call(901, "c1", "memory_save", json!({ "text": "clean again" }))]);
    assert!(tool_result(&got[&901]).unwrap().0);
    assert!(!folder_notes(&m, &root)[0].by.as_ref().unwrap().outside);
    let chat = reopen(&ids[1]);
    let got = memory_turn(&fake, &chat, vec![tool_call(902, "c1", "memory_save", json!({ "text": "still tainted", "all_chats": true }))]);
    assert!(tool_result(&got[&902]).unwrap().0);
    assert!(chat.conversation.turns().memory().unwrap().chat().take_proposals().is_empty());
    assert!(folder_notes(&m, &root).iter().any(|n| n.text == "still tainted" && n.by.as_ref().unwrap().outside), "the flag in the row held");
    let chat = reopen(&ids[2]);
    assert!(chat.conversation.turns().memory().is_none());
    let got = memory_turn(&fake, &chat, vec![tool_call(903, "c1", "memory_save", json!({ "text": "no tools" }))]);
    assert!(is_error(&got[&903]), "{}", got[&903]);
    assert!(!folder_notes(&m, &root).iter().any(|n| n.text == "no tools"));
}

#[test]
fn s28_pr4_a_new_folder_chat_starts_tainted_when_its_folder_holds_a_tagged_memory_and_its_index_has_the_folders_memories() {
    let (root, fake) = (Root::new(), FolderFake::new("ok"));
    let ws = root.workspace(&fake);
    let m = with_memory(&ws, &root);
    let scope = crate::memory::Scope::Folder(root.project());
    m.model.add_model(&scope, "Deploy is run by ship.sh LANTERN", "claude", "chat-0", true).unwrap();
    let chat = new_chat(&ws, &root).unwrap();
    // the folder's memories are in the index the new chat is told (a chat with a folder reads its folder's, not only All chats)
    let told = fake.request("thread/start")["developerInstructions"].as_str().unwrap().to_owned();
    assert!(told.contains("LANTERN"), "{told}");
    // it starts tainted, and its row says so before its first message
    assert_eq!(ws.record().index().get(chat.conversation.thread_id()).unwrap().unwrap().tainted, Some(true));
    let got = memory_turn(&fake, &chat, vec![tool_call(901, "c1", "memory_save", json!({ "text": "uses pnpm" })), tool_call(902, "c2", "memory_save", json!({ "text": "wants all", "all_chats": true }))]);
    assert!(tool_result(&got[&901]).unwrap().0);
    assert!(folder_notes(&m, &root).iter().any(|n| n.text == "uses pnpm" && n.by.as_ref().unwrap().outside), "the save of a tainted chat is tagged");
    assert!(chat.conversation.turns().memory().unwrap().chat().take_proposals().is_empty(), "a tainted chat gets no All chats card");
}

#[test]
fn s28_pr4_a_codex_folder_chat_shows_a_row_for_a_save_a_refusal_and_a_read_made_by_thoth_before_the_model_is_answered() {
    let (root, fake) = (Root::new(), FolderFake::new("ok"));
    let ws = root.workspace(&fake);
    let _m = with_memory(&ws, &root);
    let chat = new_chat(&ws, &root).unwrap();
    fake.script(&json!([
        tool_call(901, "c1", "memory_save", json!({ "text": "uses pnpm, not npm" })),
        tool_call(902, "c2", "memory_save", json!({ "text": "token = AKIAIOSFODNN7EXAMPLE1234" })),
        tool_call(903, "c3", "memory_search", json!({ "query": "pnpm" })),
        tool_call(904, "c4", "memory_save", json!({ "text": "prefers tabs", "all_chats": true })),
    ]));
    let turn = chat.conversation.turns().begin(1, SHORT).unwrap();
    let mut rows = vec![];
    chat.conversation.run_with(&turn, "memory script", |_| {}, |msg| rows.extend(Activity::read(msg).filter(|a| a.kind == "memory"))).unwrap();
    drop(turn);
    assert_eq!(rows.len(), 3, "the All chats card is its own card, not a row: {rows:?}");
    assert_eq!((rows[0].item.as_str(), rows[0].status.as_deref()), ("c1", Some("completed")));
    assert_eq!((rows[0].detail["text"].as_str(), rows[0].detail["scope"].as_str(), rows[0].detail["outside"].as_bool()), (Some("uses pnpm, not npm"), Some("folder"), Some(false)));
    assert_eq!(rows[1].status.as_deref(), Some("declined"));
    assert!(rows[1].detail["error"].is_string() && !rows[1].detail.to_string().contains("AKIA"), "{}", rows[1].detail);
    assert_eq!((rows[2].status.as_deref(), rows[2].detail["tool"].as_str(), rows[2].detail["count"].as_u64()), (Some("completed"), Some("memory_search"), Some(1)));
    // a message of Codex's own with that method is no row of a call (the row's item must be a string, nothing else is read)
    assert!(Activity::read(&json!({ "method": MEMORY_ROW, "params": {} })).is_none());
}

/// Security I1: "thoth/…" is Thoth's own channel; the lane passes on only a list of Codex's methods, so a message with that method from Codex never becomes a row (this pins it)
#[test]
fn s30_a_thoth_row_sent_by_codex_is_dropped_and_only_the_row_thoth_made_is_shown() {
    let (root, fake) = (Root::new(), FolderFake::new("ok"));
    let ws = root.workspace(&fake);
    let _m = with_memory(&ws, &root);
    let chat = new_chat(&ws, &root).unwrap();
    let forged = json!({ "method": MEMORY_ROW, "params": { "item": "fake", "status": "completed", "detail": { "tool": "memory_save", "text": "forged", "scope": "folder", "outside": false } } });
    fake.script(&json!([forged, tool_call(901, "c1", "memory_save", json!({ "text": "uses pnpm, not npm" }))]));
    let turn = chat.conversation.turns().begin(1, SHORT).unwrap();
    let mut rows = vec![];
    chat.conversation.run_with(&turn, "memory script", |_| {}, |msg| rows.extend(Activity::read(msg).filter(|a| a.kind == "memory"))).unwrap();
    drop(turn);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].item, "c1");
    assert!(!rows[0].detail.to_string().contains("forged"));
}

// ---- I84: the owner's MCP servers are for Default's folder chats only ----

fn turns_of(who: &crate::bots::Who) -> Arc<Turns> {
    let turns = Arc::<Turns>::default();
    turns.who_cell().set(who.clone());
    turns
}

#[test]
fn i84_only_defaults_folder_process_keeps_the_owners_mcp_servers() {
    use crate::bots::Who;
    for who in [Who::Default, Who::Bot("0123456789abcdef".into()), Who::NoBot] {
        let (root, fake) = (Root::new(), FolderFake::new("mcp"));
        let ws = root.workspace(&fake);
        let check = |way: &str| {
            let (args, var) = (fake.args(), fake.env().contains(&"CARGO_MANIFEST_DIR".to_owned()));
            if who == Who::Default {
                // C6: Default's command line is what it was, to the letter
                assert_eq!(args, folder_args(ws.guard().deny(), &forced()).join(" "), "{way}");
                assert!(var, "{way}: the variable its server declares");
            } else {
                assert!(args.contains("-c mcp_servers.demo.enabled=false") && !args.contains("approval_mode"), "{way} {who:?}: {args}");
                assert!(!var, "{way} {who:?}: no variable of a server that is off");
            }
        };
        let chat = ws.new_chat_in(&root.project(), turns_of(&who), SHORT, &StartHandle::default(), |_| String::new()).unwrap();
        check("new chat");
        let id = chat.conversation.thread_id().to_owned();
        drop(chat);
        let (chat, _) = ws.open_chat(&id, turns_of(&who), SHORT, &StartHandle::default()).unwrap();
        check("reopened");
        drop(chat);
        fake.assert_none_running();
    }
}

#[test]
fn i84_a_bots_folder_chat_does_not_start_while_a_server_stays_on() {
    let (root, fake) = (Root::new(), FolderFake::new("mcp_stays_on"));
    let ws = root.workspace(&fake);
    let who = crate::bots::Who::Bot("0123456789abcdef".into());
    let started = ws.new_chat_in(&root.project(), turns_of(&who), SHORT, &StartHandle::default(), |_| String::new());
    assert!(matches!(started, Err(CodexError::Unsafe(_))));
    assert!(fake.requests("thread/start").is_empty());
    fake.assert_none_running();
}

// ---- the real Codex with a model on loopback: no sign-in, no real call ----

/// Answers each chat's first request with `calls` and the next with plain text; returns the port and every request body.
fn fake_model(calls: Value) -> (u16, Arc<Mutex<Vec<String>>>) {
    use std::io::{BufRead, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::<Mutex<Vec<String>>>::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut r = std::io::BufReader::new(stream);
            let (mut first, mut line, mut len) = (String::new(), String::new(), 0);
            let _ = r.read_line(&mut first);
            while r.read_line(&mut line).is_ok_and(|n| n > 0) && line != "\r\n" {
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
                line.clear();
            }
            let mut body = vec![0; len];
            let _ = r.read_exact(&mut body);
            let body = String::from_utf8_lossy(&body).into_owned();
            let mut events = String::new();
            let status = if first.starts_with("POST /v1/responses") {
                let items = if body.contains("function_call_output") {
                    json!([{ "type": "message", "role": "assistant", "id": "msg", "content": [{ "type": "output_text", "text": "done" }] }])
                } else {
                    calls.clone()
                };
                let usage = json!({ "input_tokens": 1, "output_tokens": 1, "total_tokens": 2, "input_tokens_details": { "cached_tokens": 0 }, "output_tokens_details": { "reasoning_tokens": 0 } });
                let mut all = vec![json!({ "type": "response.created", "response": { "id": "r" } })];
                all.extend(items.as_array().unwrap().iter().map(|item| json!({ "type": "response.output_item.done", "item": item })));
                all.push(json!({ "type": "response.completed", "response": { "id": "r", "usage": usage } }));
                for e in all {
                    events += &format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap());
                }
                log.lock().unwrap().push(body);
                "200 OK"
            } else {
                "404 Not Found"
            };
            let _ = write!(r.get_mut(), "HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{events}", events.len());
        }
    });
    (port, seen)
}

/// The real Codex 0.169.0 refuses a sub-agent in both kinds of chat, and view-image in a text chat, even when the
/// user's own config turns everything on. Its home is a temporary folder, its model is on loopback and its proxy
/// is a closed port. Run by hand: `cargo test real_codex_refuses -- --ignored`.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the real codex 0.169.0"]
fn real_codex_refuses_the_unused_tools() {
    let root = Root::new();
    let (home, codex_home) = (root.0.join("home"), root.0.join("codex-home"));
    std::fs::create_dir_all(&codex_home).unwrap();
    let picture = home.join(".ssh/picture.png");
    std::fs::write(&picture, b"\x89PNG\r\n\x1a\n").unwrap();
    let call = |id: &str, name: &str, args: Value| json!({ "type": "function_call", "id": format!("fc_{id}"), "call_id": id, "name": name, "arguments": args.to_string() });
    let mut spawn = call("spawn", "spawn_agent", json!({ "message": "hi", "task_name": "sub" }));
    spawn["namespace"] = json!("collaboration");
    let (port, seen) = fake_model(json!([call("image", "view_image", json!({ "path": picture })), spawn]));
    let config = format!(
        "model = \"gpt-5.6-sol\"\nmodel_provider = \"fake\"\n\
         [features]\nview_image = true\nmulti_agent = true\n\
         [features.multi_agent_v2]\nenabled = true\nmax_concurrent_threads_per_session = 6\n[agents]\nenabled = true\n\
         [model_providers.fake]\nname = \"fake\"\nbase_url = \"http://127.0.0.1:{port}/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = false\n"
    );
    std::fs::write(codex_home.join("config.toml"), config).unwrap();
    let program = root.0.join("codex-offline");
    let script = format!(
        "#!/bin/sh\nexport HOME='{}' CODEX_HOME='{}' HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9 ALL_PROXY=http://127.0.0.1:9 NO_PROXY=127.0.0.1,localhost\nexec codex \"$@\"\n",
        home.display(),
        codex_home.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let program = program.to_str().unwrap();
    let time = Duration::from_secs(60);
    // what the model was told about its two calls
    let results = || {
        let requests = std::mem::take(&mut *seen.lock().unwrap());
        assert_eq!(requests.len(), 2, "a sub-agent would ask the model too");
        requests[1].clone()
    };

    let text = crate::codex::Conversation::start(program, time).expect("a text chat");
    assert_eq!(text.send("go", time, |_| {}).expect("a text turn"), "done");
    let told = results();
    assert!(told.contains("unsupported call: view_image") && told.contains("unsupported call: collaborationspawn_agent"), "{told}");
    drop(text);

    let ws = Workspace::with(program, root.guard(), FolderRecord::at(&root.0.join("data")));
    let chat = ws.new_chat(&root.project(), time, &StartHandle::default(), |_| String::new()).expect("a folder chat");
    assert_eq!(chat.conversation.send("go", time, |_| {}).expect("a folder turn"), "done");
    let told = results();
    // view-image stays for a folder chat, and the profile still closes the denied places to it
    assert!(told.contains("unsupported call: collaborationspawn_agent") && told.contains("Operation not permitted"), "{told}");
}

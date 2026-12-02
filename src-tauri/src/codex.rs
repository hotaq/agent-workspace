//! Talks to `codex app-server` (JSON-RPC, one JSON object per line on stdin/stdout).
//!
//! Message shapes follow the schema that `codex app-server generate-json-schema` prints for
//! Codex [`CODEX_VERSION`]; the files we use are in `codex-schema/0.169.0/` and the tests check
//! every request against them.
//!
//! Safety: Codex runs with a read-only sandbox and approval policy `never`; its shell, exec,
//! code-mode host, shell snapshot, browser, computer-use, image, plugin, app and web-search tools are off; every MCP server from
//! the user's Codex config is turned off; any approval request that still arrives is declined.
//! The sign-in stays with Codex: this module never reads or writes its auth files.

use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// The Codex version whose app-server schema this module was written against.
pub const CODEX_VERSION: &str = "0.169.0";
/// A reasonable limit for one question.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, PartialEq)]
pub enum CodexError {
    /// `codex` could not be started (not installed or not on PATH).
    NotInstalled,
    /// Codex is installed but nobody has signed in (`codex login`).
    NotSignedIn,
    /// The installed Codex is a different version from the one this code was written for.
    WrongVersion { found: String },
    /// The app-server exited before the answer arrived.
    ProcessDied,
    /// No answer before the time limit.
    Timeout,
    /// The turn ended without an answer (failed or interrupted), with Codex's message.
    TurnFailed(String),
    /// Something we cannot work with: a JSON-RPC error, an unexpected reply, or a setting we could not turn off.
    Protocol(String),
}

impl std::fmt::Display for CodexError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::NotInstalled => write!(f, "Codex is not installed (could not start `codex app-server`)"),
            Self::NotSignedIn => write!(f, "Codex is not signed in: run `codex login` once"),
            Self::WrongVersion { found } => write!(
                f,
                "Codex {found} is installed, but agent-workspace was written for Codex {CODEX_VERSION}; install {CODEX_VERSION} or update the app"
            ),
            Self::ProcessDied => write!(f, "Codex stopped before it answered"),
            Self::Timeout => write!(f, "Codex did not answer in time"),
            Self::TurnFailed(msg) => write!(f, "Codex could not answer: {msg}"),
            Self::Protocol(msg) => write!(f, "unexpected reply from Codex: {msg}"),
        }
    }
}

impl std::error::Error for CodexError {}

/// Sends `text` to a fresh Codex app-server and returns the final answer.
/// The app-server is always stopped before this returns.
pub fn ask(program: &str, text: &str, timeout: Duration) -> Result<String, CodexError> {
    let deadline = Instant::now() + timeout;
    // First start: learn which MCP servers the user's Codex config would start, so the real run can turn each one off
    // (an empty `mcp_servers` override does not remove them). MCP servers only start with a turn, so none run here.
    let user_mcp = {
        let mut probe = Server::start(program, &[])?;
        probe.handshake(deadline)?;
        probe.enabled_mcp_servers(deadline)?
    };
    let mut server = Server::start(program, &user_mcp)?;
    server.handshake(deadline)?;
    let still_on = server.enabled_mcp_servers(deadline)?;
    if !still_on.is_empty() {
        return Err(CodexError::Protocol(format!("could not turn off MCP servers: {}", still_on.join(", "))));
    }
    let thread = server.request("thread/start", thread_start_params(), deadline)?;
    let thread_id = thread["thread"]["id"].as_str().ok_or_else(|| bad("thread/start without thread.id"))?.to_owned();
    server.request("turn/start", turn_start_params(&thread_id, text), deadline)?;
    server.answer(deadline)
}

// ---- requests (shapes from codex-schema/0.169.0) ----

fn initialize_params() -> Value {
    json!({ "clientInfo": { "name": "agent-workspace", "version": env!("CARGO_PKG_VERSION") } })
}

fn thread_start_params() -> Value {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    json!({
        "approvalPolicy": "never",
        "sandbox": "read-only",
        "ephemeral": true, // nothing saved in Codex's session history
        "cwd": std::env::temp_dir().to_string_lossy(),
        // Codex has no tools here, so it can only know the time if we tell it
        "developerInstructions": format!("The current time is {} UTC.", utc(now)),
    })
}

/// Unix seconds → "2026-12-02 10:05" (UTC), days-to-date from Howard Hinnant's `civil_from_days`
fn utc(secs: u64) -> String {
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

fn turn_start_params(thread_id: &str, text: &str) -> Value {
    json!({ "threadId": thread_id, "input": [{ "type": "text", "text": text }] })
}

/// Command-line settings for every app-server we start.
fn safe_args(user_mcp: &[String]) -> Vec<String> {
    let mut args: Vec<String> = ["app-server", "--listen", "stdio://"].map(String::from).to_vec();
    for feature in [
        "shell_tool", "unified_exec", "browser_use", "browser_use_external", "computer_use", "in_app_browser",
        "image_generation", "plugins", "remote_plugin", "apps", "tool_suggest", "code_mode_host",
        "shell_snapshot", // starts the user's login shell to copy its environment
    ] {
        args.extend(["--disable".into(), feature.into()]);
    }
    for setting in [
        "sandbox_mode=\"read-only\"", "approval_policy=\"never\"", "web_search=\"disabled\"", "notify=[]", "hooks={}",
        "allow_login_shell=false", "history.persistence=\"none\"", "check_for_update_on_startup=false",
    ] {
        args.extend(["-c".into(), setting.into()]);
    }
    for name in user_mcp {
        args.extend(["-c".into(), format!("mcp_servers.{name}.enabled=false")]);
    }
    args
}

/// The reply to an approval request: always no. Requests we do not know get a JSON-RPC error.
fn decline(method: &str) -> Result<Value, &'static str> {
    match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => Ok(json!({ "decision": "decline" })),
        "applyPatchApproval" | "execCommandApproval" => {
            Ok(json!({ "decision": { "denied": { "rejection": "agent-workspace does not allow commands or file changes" } } }))
        }
        "mcpServer/elicitation/request" => Ok(json!({ "action": "decline" })),
        _ => Err("agent-workspace does not allow this request"),
    }
}

fn bad(msg: &str) -> CodexError {
    CodexError::Protocol(msg.into())
}

// ---- one app-server process ----

struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<Value>,
    next_id: u64,
    /// Notifications that arrived while waiting for a response
    pending: VecDeque<Value>,
}

impl Server {
    fn start(program: &str, user_mcp: &[String]) -> Result<Self, CodexError> {
        let mut child = Command::new(program)
            .args(safe_args(user_mcp))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()) // its log can hold account details; never copied
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => CodexError::NotInstalled,
                _ => CodexError::Protocol(format!("could not start Codex: {e}")),
            })?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let (tx, lines) = mpsc::channel();
        // Ends by itself when the process closes stdout
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
                if tx.send(value).is_err() {
                    break;
                }
            }
        });
        Ok(Self { stdin: child.stdin.take(), child, lines, next_id: 0, pending: VecDeque::new() })
    }

    fn send(&mut self, msg: Value) -> Result<(), CodexError> {
        let stdin = self.stdin.as_mut().ok_or(CodexError::ProcessDied)?;
        writeln!(stdin, "{msg}").and_then(|_| stdin.flush()).map_err(|_| CodexError::ProcessDied)
    }

    /// The next message from the server; approval requests are answered (declined) on the way.
    fn next(&mut self, deadline: Instant) -> Result<Value, CodexError> {
        loop {
            let wait = deadline.saturating_duration_since(Instant::now());
            let msg = self.lines.recv_timeout(wait).map_err(|e| match e {
                RecvTimeoutError::Timeout => CodexError::Timeout,
                RecvTimeoutError::Disconnected => CodexError::ProcessDied,
            })?;
            match (msg.get("id"), msg.get("method").and_then(Value::as_str)) {
                (Some(id), Some(method)) => {
                    let reply = match decline(method) {
                        Ok(result) => json!({ "id": id, "result": result }),
                        Err(why) => json!({ "id": id, "error": { "code": -32000, "message": why } }),
                    };
                    self.send(reply)?;
                }
                _ => return Ok(msg),
            }
        }
    }

    fn request(&mut self, method: &str, params: Value, deadline: Instant) -> Result<Value, CodexError> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "id": id, "method": method, "params": params }))?;
        loop {
            let msg = self.next(deadline)?;
            if msg.get("id").and_then(Value::as_u64) != Some(id) {
                self.pending.push_back(msg);
                continue;
            }
            if let Some(err) = msg.get("error") {
                let text = err["message"].as_str().unwrap_or("error without a message");
                return Err(CodexError::Protocol(format!("{method}: {text}")));
            }
            return msg.get("result").cloned().ok_or_else(|| bad("response without a result"));
        }
    }

    /// initialize + version check + initialized + sign-in check
    fn handshake(&mut self, deadline: Instant) -> Result<(), CodexError> {
        let init = self.request("initialize", initialize_params(), deadline)?;
        let agent = init["userAgent"].as_str().ok_or_else(|| bad("initialize without userAgent"))?;
        let found = version_in(agent);
        if found != CODEX_VERSION {
            return Err(CodexError::WrongVersion { found: found.into() });
        }
        self.send(json!({ "method": "initialized" }))?;
        let account = self.request("account/read", json!({}), deadline)?;
        if account["account"].is_null() && account["requiresOpenaiAuth"] != json!(false) {
            return Err(CodexError::NotSignedIn);
        }
        Ok(())
    }

    /// Names of MCP servers in the effective Codex config that are not turned off.
    /// `mcp_servers` is an untyped extra key of `Config` in the 0.169.0 schema; the version check keeps this honest.
    fn enabled_mcp_servers(&mut self, deadline: Instant) -> Result<Vec<String>, CodexError> {
        let read = self.request("config/read", json!({}), deadline)?;
        let Some(servers) = read["config"]["mcp_servers"].as_object() else { return Ok(vec![]) };
        let mut on: Vec<String> =
            servers.iter().filter(|(_, s)| s["enabled"] != json!(false)).map(|(name, _)| name.clone()).collect();
        on.sort();
        Ok(on)
    }

    /// Waits for the turn to finish; the answer is the last agent message of the turn.
    fn answer(&mut self, deadline: Instant) -> Result<String, CodexError> {
        let mut last = None;
        loop {
            let msg = match self.pending.pop_front() {
                Some(msg) => msg,
                None => self.next(deadline)?,
            };
            let params = &msg["params"];
            match msg["method"].as_str() {
                Some("item/completed") if params["item"]["type"] == "agentMessage" => {
                    last = params["item"]["text"].as_str().map(String::from);
                }
                Some("turn/completed") => {
                    let turn = &params["turn"];
                    return match turn["status"].as_str() {
                        Some("completed") => last.ok_or_else(|| CodexError::TurnFailed("no answer text".into())),
                        _ => Err(CodexError::TurnFailed(
                            turn["error"]["message"].as_str().unwrap_or("the turn did not complete").into(),
                        )),
                    };
                }
                _ => {}
            }
        }
    }
}

/// "agent-workspace/0.169.0 (Mac OS ...)" → "0.169.0"
fn version_in(user_agent: &str) -> &str {
    user_agent.split_once('/').map_or("", |(_, rest)| rest.split(' ').next().unwrap_or(""))
}

impl Drop for Server {
    /// Always stop the process: close stdin (the app-server exits on EOF), give it a moment, then kill it.
    fn drop(&mut self) {
        drop(self.stdin.take());
        let until = Instant::now() + Duration::from_millis(500);
        while Instant::now() < until {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    /// A small `codex` stand-in: a shell script that runs tests/fake-codex.py in one mode.
    struct Fake {
        dir: PathBuf,
    }

    impl Fake {
        fn new(mode: &str) -> Self {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("aw-fake-codex-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let py = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-codex.py");
            let script = format!(
                "#!/bin/sh\nFAKE_MODE={mode} FAKE_PID_FILE='{}' exec python3 '{}' \"$@\"\n",
                dir.join("pids").display(),
                py.display()
            );
            let bin = dir.join("codex");
            std::fs::write(&bin, script).unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
            Self { dir }
        }

        fn ask(&self, timeout: Duration) -> Result<String, CodexError> {
            ask(self.dir.join("codex").to_str().unwrap(), "what time is it?", timeout)
        }

        /// Every fake process started for this test has exited.
        fn assert_none_running(&self) {
            let pids = std::fs::read_to_string(self.dir.join("pids")).unwrap_or_default();
            assert!(!pids.trim().is_empty(), "the fake never started");
            for pid in pids.lines() {
                let alive = Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success();
                assert!(!alive, "fake app-server {pid} is still running");
            }
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const SHORT: Duration = Duration::from_secs(10);

    #[test]
    fn answers_and_declines_every_approval() {
        let fake = Fake::new("ok");
        // the command approval was declined and the unknown request got an error, not an answer
        assert_eq!(fake.ask(SHORT).unwrap(), "It is 12:00. command=decline other=error");
        fake.assert_none_running();
    }

    #[test]
    fn not_installed() {
        assert_eq!(ask("/nonexistent/codex", "hi", SHORT), Err(CodexError::NotInstalled));
    }

    #[test]
    fn not_signed_in() {
        let fake = Fake::new("not_signed_in");
        assert_eq!(fake.ask(SHORT), Err(CodexError::NotSignedIn));
        fake.assert_none_running();
    }

    #[test]
    fn wrong_version_says_which() {
        let fake = Fake::new("old_version");
        let err = fake.ask(SHORT).unwrap_err();
        assert_eq!(err, CodexError::WrongVersion { found: "0.150.0".into() });
        assert!(err.to_string().contains("Codex 0.150.0 is installed") && err.to_string().contains("0.169.0"));
        fake.assert_none_running();
    }

    #[test]
    fn process_died() {
        let fake = Fake::new("die");
        assert_eq!(fake.ask(SHORT), Err(CodexError::ProcessDied));
        fake.assert_none_running();
    }

    #[test]
    fn timeout_stops_the_process() {
        let fake = Fake::new("hang");
        let started = Instant::now();
        assert_eq!(fake.ask(Duration::from_secs(2)), Err(CodexError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(5));
        fake.assert_none_running();
    }

    #[test]
    fn failed_turn_gives_codex_message() {
        let fake = Fake::new("fail");
        assert_eq!(fake.ask(SHORT), Err(CodexError::TurnFailed("boom".into())));
        fake.assert_none_running();
    }

    #[test]
    fn utc_dates() {
        assert_eq!(utc(0), "1970-01-01 00:00");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00"); // leap day
        assert_eq!(utc(1_796_205_900), "2026-12-02 10:05");
        assert_eq!(utc(4_107_542_399), "2100-02-28 23:59"); // 2100 is not a leap year
    }

    #[test]
    fn version_parsing() {
        assert_eq!(version_in("agent-workspace/0.169.0 (Mac OS 27.2.1; arm64) unknown"), "0.169.0");
        assert_eq!(version_in("no version"), "");
    }

    #[test]
    fn safe_args_turn_everything_off() {
        let args = safe_args(&["computer_use".into()]).join(" ");
        for part in [
            "--disable shell_tool", "--disable unified_exec", "--disable computer_use", "--disable plugins", "--disable apps",
            "--disable code_mode_host", "--disable shell_snapshot",
            "-c sandbox_mode=\"read-only\"", "-c approval_policy=\"never\"", "-c notify=[]",
            "-c mcp_servers.computer_use.enabled=false",
        ] {
            assert!(args.contains(part), "missing {part}");
        }
    }

    // ---- requests match the generated schema (codex-schema/0.169.0) ----

    fn schema(file: &str) -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("codex-schema").join(CODEX_VERSION).join(file);
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// Every key we send is in the schema, and every required key is sent.
    fn assert_fits(value: &Value, schema: &Value) {
        let props = schema["properties"].as_object().unwrap();
        for key in value.as_object().unwrap().keys() {
            assert!(props.contains_key(key), "{key} is not in the schema");
        }
        for key in schema["required"].as_array().into_iter().flatten() {
            assert!(value.get(key.as_str().unwrap()).is_some(), "required {key} missing");
        }
    }

    /// All enum strings anywhere in a schema file
    fn enums(schema: &Value) -> Vec<String> {
        let mut out = vec![];
        let mut stack = vec![schema];
        while let Some(v) = stack.pop() {
            match v {
                Value::Object(map) => {
                    if let Some(Value::Array(values)) = map.get("enum") {
                        out.extend(values.iter().filter_map(|e| e.as_str().map(String::from)));
                    }
                    stack.extend(map.values());
                }
                Value::Array(items) => stack.extend(items),
                _ => {}
            }
        }
        out
    }

    fn methods(file: &str) -> Vec<String> {
        schema(file)["oneOf"].as_array().unwrap().iter().map(|v| v["properties"]["method"]["enum"][0].as_str().unwrap().into()).collect()
    }

    #[test]
    fn requests_match_schema() {
        assert_fits(&initialize_params(), &schema("v1/InitializeParams.json"));
        assert_fits(&initialize_params()["clientInfo"], &schema("v1/InitializeParams.json")["definitions"]["ClientInfo"]);
        assert_fits(&thread_start_params(), &schema("v2/ThreadStartParams.json"));
        let turn = turn_start_params("t1", "hi");
        assert_fits(&turn, &schema("v2/TurnStartParams.json"));
        let text_input = &schema("v2/TurnStartParams.json")["definitions"]["UserInput"]["oneOf"][0];
        assert_fits(&turn["input"][0], text_input);
        let start = schema("v2/ThreadStartParams.json");
        assert!(enums(&start["definitions"]["SandboxMode"]).contains(&"read-only".into()));
        assert!(enums(&start["definitions"]["AskForApproval"]).contains(&"never".into()));
        for m in ["initialize", "account/read", "config/read", "thread/start", "turn/start"] {
            assert!(methods("ClientRequest.json").contains(&m.into()), "{m}");
        }
        assert!(methods("ClientNotification.json").contains(&"initialized".into()));
    }

    #[test]
    fn declines_match_schema() {
        for (method, file, field) in [
            ("item/commandExecution/requestApproval", "CommandExecutionRequestApprovalResponse.json", "decision"),
            ("item/fileChange/requestApproval", "FileChangeRequestApprovalResponse.json", "decision"),
            ("applyPatchApproval", "ApplyPatchApprovalResponse.json", "decision"),
            ("execCommandApproval", "ExecCommandApprovalResponse.json", "decision"),
            ("mcpServer/elicitation/request", "McpServerElicitationRequestResponse.json", "action"),
        ] {
            let reply = decline(method).unwrap();
            let file = schema(file);
            // a plain enum string ("decline"), or a one-key object variant ({"denied": {...}}) with all its required fields
            let value = match &reply[field] {
                Value::String(v) => {
                    assert!(enums(&file).contains(v), "{method}: {v}");
                    v.clone()
                }
                Value::Object(obj) => {
                    let (key, inner) = obj.iter().next().unwrap();
                    let variant = file["definitions"].as_object().unwrap().values()
                        .flat_map(|d| d["oneOf"].as_array().into_iter().flatten())
                        .find(|v| v["required"] == json!([key])).unwrap_or_else(|| panic!("{method}: no {key} variant"));
                    assert_fits(inner, &variant["properties"][key]);
                    key.clone()
                }
                other => panic!("{method}: {other}"),
            };
            assert!(value.starts_with("de"), "{method} must be a refusal, got {value}");
            assert!(methods("ServerRequest.json").contains(&method.into()), "{method}");
        }
        // every other server request (permissions, tool calls, user input, auth refresh...) gets a JSON-RPC error
        assert!(decline("item/permissions/requestApproval").is_err() && decline("item/tool/call").is_err());
    }

    #[test]
    fn responses_we_read_are_in_schema() {
        assert!(schema("v1/InitializeResponse.json")["required"].as_array().unwrap().contains(&json!("userAgent")));
        let account = schema("v2/GetAccountResponse.json");
        assert!(account["properties"]["account"].is_object() && account["properties"]["requiresOpenaiAuth"].is_object());
        assert!(schema("v2/ThreadStartResponse.json")["definitions"]["Thread"]["required"].as_array().unwrap().contains(&json!("id")));
        let item = schema("v2/ItemCompletedNotification.json");
        let agent = item["definitions"]["ThreadItem"]["oneOf"].as_array().unwrap().iter()
            .find(|v| v["properties"]["type"]["enum"][0] == "agentMessage").unwrap();
        assert!(agent["required"].as_array().unwrap().contains(&json!("text")));
        let done = schema("v2/TurnCompletedNotification.json");
        assert!(enums(&done["definitions"]["TurnStatus"]).contains(&"completed".into()));
        assert!(done["definitions"]["TurnError"]["required"].as_array().unwrap().contains(&json!("message")));
        // `mcp_servers` is not a typed field: Config allows extra keys, and 0.169.0 puts the servers there
        assert_eq!(schema("v2/ConfigReadResponse.json")["definitions"]["Config"]["additionalProperties"], json!(true));
    }
}

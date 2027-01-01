//! FD-bound reader and safe deleter for Claude CLI session JSONL files.
use crate::codex::{ChatInfo, CodexError, HISTORY_TURNS, HistoryItem, HistoryTurn};
use crate::engine::EngineId;
use serde_json::Value;
use std::ffi::{CStr, CString};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Largest session JSONL file read (16 MiB).
pub(crate) const MAX_SESSION_BYTES: u64 = 16 * 1024 * 1024;
/// Largest single JSONL line parsed (1 MiB).
const MAX_LINE_BYTES: usize = 1024 * 1024;
/// Maximum lines scanned in one session file.
const MAX_LINES: usize = 50_000;
/// The most commands waiting for their result while a session is read (the rest show no row)
const MAX_PENDING_COMMANDS: usize = 1024;
/// Maximum title characters (matches Codex preview limit).
const MAX_TITLE_CHARS: usize = 200;

/// Full data read from a saved Claude session file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SavedSession {
    pub(crate) info: ChatInfo,
    pub(crate) model: String,
    pub(crate) turns: Vec<HistoryTurn>,
    /// S36: the CLI compacted it, so it has been told the instructions of a later start (full reads only)
    pub(crate) compacted: bool,
}

/// Encodes `cwd` using the pinned Claude CLI 2.1.309 project directory naming rule.
pub(crate) fn encode_cwd(cwd: &Path) -> Result<String, CodexError> {
    let raw = cwd
        .to_str()
        .ok_or(CodexError::Unsafe("non-UTF-8 Claude working directory"))?;
    let encoded: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    if encoded.len() <= 200 {
        return Ok(encoded);
    }
    let mut hash: i32 = 0;
    for unit in raw.encode_utf16() {
        hash = hash
            .wrapping_shl(5)
            .wrapping_sub(hash)
            .wrapping_add(i32::from(unit));
    }
    Ok(format!("{}-{}", &encoded[..200], base36(hash.unsigned_abs())))
}

fn base36(mut n: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

fn open_dir_nofollow(path: &Path, exact_mode: Option<u32>) -> Result<Option<File>, CodexError> {
    let c_path = CString::new(path.as_os_str().as_encoded_bytes())
        .map_err(|_| CodexError::Unsafe("invalid Claude directory path"))?;
    // SAFETY: c_path is a valid NUL-terminated path and open flags are constants.
    let fd = unsafe {
        libc::open(
            c_path.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        let err = io::Error::last_os_error();
        return match err.raw_os_error() {
            Some(libc::ENOENT) => Ok(None),
            _ => Err(CodexError::Unsafe("unsafe Claude directory")),
        };
    }
    // SAFETY: fd was just opened by libc::open.
    let file = unsafe { File::from_raw_fd(fd) };
    check_dir_meta(&file, exact_mode)?;
    Ok(Some(file))
}

fn open_subdir(parent: &File, name: &str, exact_mode: Option<u32>) -> Result<Option<File>, CodexError> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(CodexError::Unsafe("invalid Claude directory name"));
    }
    let c_name =
        CString::new(name).map_err(|_| CodexError::Unsafe("invalid Claude directory name"))?;
    // SAFETY: parent is a valid open directory fd and c_name is NUL-terminated.
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            c_name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        let err = io::Error::last_os_error();
        return match err.raw_os_error() {
            Some(libc::ENOENT) => Ok(None),
            _ => Err(CodexError::Unsafe("unsafe Claude directory")),
        };
    }
    // SAFETY: fd was just opened by libc::openat.
    let file = unsafe { File::from_raw_fd(fd) };
    check_dir_meta(&file, exact_mode)?;
    Ok(Some(file))
}

fn check_dir_meta(dir: &File, exact_mode: Option<u32>) -> Result<(), CodexError> {
    let meta = dir
        .metadata()
        .map_err(|_| CodexError::Unsafe("Claude directory unreadable"))?;
    let mode = meta.permissions().mode() & 0o777;
    let mode_ok = match exact_mode {
        Some(expected) => mode == expected,
        None => mode & 0o022 == 0,
    };
    if !meta.file_type().is_dir() || meta.uid() != crate::codex::user_id() || !mode_ok {
        return Err(CodexError::Unsafe("unsafe Claude directory permissions"));
    }
    Ok(())
}

/// Opens `<data>/accounts/<account>/projects/<encoded-cwd>` without creating directories or following symlinks.
pub(crate) fn open_project_dir(data: &Path, account: &str) -> Result<Option<File>, CodexError> {
    open_project_dir_for(data, account, None)
}

/// [`open_project_dir`] for a folder chat (`folder`: its real folder, the process's cwd) or, with none, the text chats'
pub(crate) fn open_project_dir_for(data: &Path, account: &str, folder: Option<&Path>) -> Result<Option<File>, CodexError> {
    if account.is_empty()
        || account.len() > 64
        || !account
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(CodexError::Unsafe("invalid Claude account"));
    }
    let Some(accounts) = open_dir_nofollow(&data.join("accounts"), Some(0o700))? else {
        return Ok(None);
    };
    let Some(acct_dir) = open_subdir(&accounts, account, Some(0o700))? else {
        return Ok(None);
    };
    let encoded = match folder {
        Some(folder) => encode_cwd(folder)?,
        None => {
            // Verify cwd exists as a private 0700 directory (no symlinks) before computing its encoded name.
            let Some(_cwd_fd) = open_subdir(&acct_dir, "cwd", Some(0o700))? else {
                return Ok(None);
            };
            let canonical_cwd = fs::canonicalize(data.join("accounts").join(account).join("cwd"))
                .map_err(|_| CodexError::Unsafe("Claude working directory unavailable"))?;
            encode_cwd(&canonical_cwd)?
        }
    };
    let Some(projects) = open_subdir(&acct_dir, "projects", None)? else {
        return Ok(None);
    };
    open_subdir(&projects, &encoded, None)
}

/// Opens a session JSONL file safely via `openat` + `fstat` on the open FD.
fn open_session_file(proj_dir: &File, id: &str) -> Result<File, CodexError> {
    open_session_file_sized(proj_dir, id, true)
}

/// [`open_session_file`]; with `limit` off the size is not checked, for a caller that only needs to know the file is there
fn open_session_file_sized(proj_dir: &File, id: &str, limit: bool) -> Result<File, CodexError> {
    if !crate::codex::valid_id(id) {
        return Err(CodexError::BadId);
    }
    let name = format!("{id}.jsonl");
    let c_name = CString::new(name).map_err(|_| CodexError::BadId)?;
    // SAFETY: proj_dir is a verified open directory fd and c_name is NUL-terminated.
    let fd = unsafe {
        libc::openat(
            proj_dir.as_raw_fd(),
            c_name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        let err = io::Error::last_os_error();
        return match err.raw_os_error() {
            Some(libc::ENOENT) => Err(CodexError::Missing),
            Some(libc::ELOOP) => Err(CodexError::Unsafe("Claude session file is a symlink")),
            _ => Err(CodexError::Unsafe("Claude session file unreadable")),
        };
    }
    // SAFETY: fd was just opened by libc::openat.
    let file = unsafe { File::from_raw_fd(fd) };
    let meta = file
        .metadata()
        .map_err(|_| CodexError::Unsafe("Claude session file metadata unreadable"))?;
    if !meta.file_type().is_file()
        || meta.uid() != crate::codex::user_id()
        || meta.nlink() != 1
        || meta.permissions().mode() & 0o077 != 0
        || (limit && meta.len() > MAX_SESSION_BYTES)
    {
        return Err(CodexError::Unsafe("Claude session file failed safety checks"));
    }
    Ok(file)
}

/// Whether the CLI has saved this session: its `<id>.jsonl` is in the chat's own project folder (`folder`: a folder chat's
/// real folder, none for a text chat). Opened without following links, like every other read here. A chat whose first turn
/// never reached the CLI's record (it failed on sign-in, or was stopped first) has no file, and `--resume` of it fails.
pub(crate) fn session_saved(data: &Path, account: &str, folder: Option<&Path>, id: &str) -> Result<bool, CodexError> {
    let Some(proj_dir) = open_project_dir_for(data, account, folder)? else {
        return Ok(false);
    };
    // a long chat is still saved: the size limit is for reading its history, not for the CLI's own `--resume`
    match open_session_file_sized(&proj_dir, id, false) {
        Ok(_) => Ok(true),
        Err(CodexError::Missing) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Reads summary metadata (`ChatInfo`) from a session file inside an already-opened project dir.
pub(crate) fn read_summary_in(proj_dir: &File, id: &str) -> Result<ChatInfo, CodexError> {
    let file = open_session_file(proj_dir, id)?;
    let parsed = parse_session_file(file, id, false)?;
    Ok(parsed.info)
}

/// Reads full session metadata, allowed model, and history turns from disk without starting a process.
pub(crate) fn read_session(data: &Path, account: &str, id: &str) -> Result<SavedSession, CodexError> {
    read_session_for(data, account, None, id)
}

/// A line the CLI writes around a slash command it ran (`<command-name>/compact</command-name>…`, its `<local-command-stdout>`): a whole
/// text that starts with one of its tags, never a part of a longer message
fn is_command_wrapper(text: &str) -> bool {
    const TAGS: [&str; 5] = ["<command-name>", "<command-message>", "<local-command-stdout>", "<local-command-stderr>", "<local-command-caveat>"];
    let text = text.trim_start();
    TAGS.iter().any(|tag| text.starts_with(tag))
}

/// [`read_session`] of a chat in `folder` (a folder chat), or of a text chat with none
pub(crate) fn read_session_for(data: &Path, account: &str, folder: Option<&Path>, id: &str) -> Result<SavedSession, CodexError> {
    if !crate::codex::valid_id(id) {
        return Err(CodexError::BadId);
    }
    let Some(proj_dir) = open_project_dir_for(data, account, folder)? else {
        return Err(CodexError::Missing);
    };
    let file = open_session_file(&proj_dir, id)?;
    parse_session_file(file, id, true)
}

fn parse_session_file(file: File, id: &str, full: bool) -> Result<SavedSession, CodexError> {
    let mtime = file
        .metadata()
        .map_err(|_| CodexError::Unsafe("Claude session file metadata unreadable"))?
        .mtime();
    let mut reader = BufReader::new(file.take(MAX_SESSION_BYTES + 1));
    let mut total_bytes: u64 = 0;
    let mut lines_read: usize = 0;
    let mut buf = Vec::new();

    let mut title: Option<String> = None;
    let mut created_at: Option<i64> = None;
    let mut updated_at: Option<i64> = None;
    let mut assistant_model: Option<String> = None;
    let mut request_model: Option<String> = None;
    let mut turns: Vec<HistoryTurn> = Vec::new();
    let mut compacted = false;
    // the commands the model asked for (S21), by the id of the call, until their results come: (command, cwd)
    let mut pending: HashMap<String, (String, String)> = HashMap::new();

    loop {
        buf.clear();
        let n = read_bounded_line(&mut reader, &mut buf, MAX_LINE_BYTES)
            .map_err(|_| CodexError::Unsafe("Claude session file read failed"))?;
        if n == 0 {
            break;
        }
        total_bytes = total_bytes.saturating_add(n as u64);
        if total_bytes > MAX_SESSION_BYTES {
            return Err(CodexError::Unsafe("Claude session file too large"));
        }
        lines_read += 1;
        if lines_read > MAX_LINES {
            return Err(CodexError::Unsafe("Claude session file has too many lines"));
        }
        if buf.len() > MAX_LINE_BYTES {
            continue; // oversized line truncated and skipped safely
        }
        let Ok(line) = std::str::from_utf8(&buf) else {
            continue;
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Fast path for list summary: only user/assistant lines affect title and timestamps.
        if !full && !line.contains("\"user\"") && !line.contains("\"assistant\"") {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue; // bad lines skipped
        };
        let Some(obj) = value.as_object() else {
            continue;
        };
        if obj
            .get("parent_tool_use_id")
            .is_some_and(|v| !v.is_null())
            || obj.get("isSidechain").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let Some(kind) = obj.get("type").and_then(Value::as_str) else {
            continue;
        };
        let ts = obj
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339_secs);
        match kind {
            "system" if full => compacted |= value["subtype"] == "compact_boundary",
            "api-request" if full => {
                if let Some(m) = value["params"]["model"].as_str() {
                    request_model = Some(m.to_owned());
                }
            }
            "user" => {
                let Some(message) = obj.get("message").and_then(Value::as_object) else {
                    continue;
                };
                if message.get("role").and_then(Value::as_str) != Some("user") {
                    continue;
                }
                if full && !pending.is_empty() {
                    for block in message.get("content").and_then(Value::as_array).into_iter().flatten() {
                        if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                            continue;
                        }
                        let Some(use_id) = block.get("tool_use_id").and_then(Value::as_str) else {
                            continue;
                        };
                        let Some((command, cwd)) = pending.remove(use_id) else {
                            continue;
                        };
                        let is_error = block.get("is_error").and_then(Value::as_bool) == Some(true);
                        let result = block.get("content").map_or_else(String::new, tool_result_text);
                        // no row where there was none live (a Stop that came first, a call nothing allowed)
                        if let (Some(last), Some(step)) = (turns.last_mut(), super::mcp::saved(use_id, &command, &cwd, &result, is_error)) {
                            last.items.push(HistoryItem { kind: "step", text: String::new(), step: Some(step) });
                        }
                    }
                }
                let text = message.get("content").and_then(extract_user_text);
                if text.as_deref().is_some_and(super::protocol::is_interrupt_marker) {
                    if let Some(last) = turns.last_mut() {
                        last.status = "interrupted".into();
                    }
                    continue;
                }
                // S25 R3: what the CLI writes for a compaction is no message of the owner: its summary, the lines it keeps for itself
                // (`isMeta`) and the wrapper of the command that was typed
                let flagged = ["isSynthetic", "isCompactSummary", "isMeta"].iter().any(|key| obj.get(*key).and_then(Value::as_bool) == Some(true));
                if flagged || text.as_deref().is_some_and(is_command_wrapper) {
                    continue;
                }
                let Some(text) = text.filter(|t| !t.is_empty()) else {
                    continue;
                };
                if let Some(t) = ts {
                    if created_at.is_none() {
                        created_at = Some(t);
                    }
                    updated_at = Some(updated_at.map_or(t, |u| u.max(t)));
                }
                if title.is_none() {
                    title = first_title_line(&text);
                }
                if full {
                    turns.push(HistoryTurn {
                        status: "interrupted".into(),
                        items: vec![HistoryItem {
                            kind: "user",
                            text,
                            step: None,
                        }],
                    });
                }
            }
            "assistant" => {
                if obj.get("isSynthetic").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                let Some(message) = obj.get("message").and_then(Value::as_object) else {
                    continue;
                };
                // a message the CLI made up ("No response requested." after a Stop) is not an answer, and its model is no
                // model of the chat: the stopped turn stays without an answer, as it showed before it was opened again
                if message.get("model").and_then(Value::as_str) == Some(super::protocol::SYNTHETIC_MODEL) {
                    continue;
                }
                if let Some(t) = ts {
                    updated_at = Some(updated_at.map_or(t, |u| u.max(t)));
                }
                if !full {
                    continue;
                }
                if let Some(m) = message
                    .get("model")
                    .and_then(Value::as_str)
                    .or_else(|| obj.get("requestedModel").and_then(Value::as_str))
                {
                    assistant_model = Some(m.to_owned());
                }
                for block in message.get("content").and_then(Value::as_array).into_iter().flatten() {
                    if block.get("type").and_then(Value::as_str) == Some("tool_use")
                        && block.get("name").and_then(Value::as_str) == Some(super::mcp::FULL_TOOL)
                        && let (Some(id), Some(command)) = (block.get("id").and_then(Value::as_str), block["input"].get("command").and_then(Value::as_str).filter(|c| !c.is_empty()))
                        && pending.len() < MAX_PENDING_COMMANDS
                    {
                        let cwd = block["input"].get("cwd").and_then(Value::as_str).unwrap_or_default();
                        pending.insert(id.to_owned(), (command.to_owned(), cwd.to_owned()));
                    }
                }
                let Some(text) = message
                    .get("content")
                    .and_then(extract_assistant_text)
                    .filter(|t| !t.is_empty())
                else {
                    continue;
                };
                // S26 PR 2: a saved answer is shown without its suggestion block, as a Codex one is (S11)
                let text = crate::memory::suggest::split(&text).0;
                if let Some(last) = turns.last_mut() {
                    if !text.is_empty() {
                        last.items.push(HistoryItem {
                            kind: "answer",
                            text,
                            step: None,
                        });
                    }
                    last.status = "completed".into();
                }
            }
            _ => {}
        }
    }

    let title = title.ok_or(CodexError::Protocol("Claude session has no user message"))?;
    let created = created_at.unwrap_or(mtime);
    let updated = updated_at.unwrap_or(mtime).max(created);
    let model = if full {
        let found = assistant_model
            .or(request_model)
            .ok_or(CodexError::Protocol("Claude session model missing"))?;
        if !super::protocol::is_allowed_model(&found) {
            return Err(CodexError::Protocol("unsupported Claude model"));
        }
        found
    } else {
        String::new()
    };
    if turns.len() > HISTORY_TURNS {
        let drop_n = turns.len() - HISTORY_TURNS;
        turns.drain(..drop_n);
    }
    // as Codex's history does: the latest steps keep their output, older ones keep only their line
    turns.reverse();
    crate::codex::trim_steps(&mut turns, crate::codex::HISTORY_STEP_BYTES);
    turns.reverse();
    Ok(SavedSession {
        info: ChatInfo {
            chat: id.to_owned(),
            title,
            created_at: created,
            updated_at: updated,
            engine: EngineId::Claude,
            now: None,
            bot: None,
        },
        model,
        turns,
        compacted,
    })
}

/// Reads one line into `out` up to `limit` bytes, discarding the rest of an oversized line cleanly.
/// Returns total bytes consumed from `reader` (0 at EOF).
fn read_bounded_line(reader: &mut impl BufRead, out: &mut Vec<u8>, limit: usize) -> io::Result<usize> {
    let mut consumed = 0usize;
    loop {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            return Ok(consumed);
        }
        let (take, done) = match avail.iter().position(|&b| b == b'\n') {
            Some(pos) => (pos + 1, true),
            None => (avail.len(), false),
        };
        if out.len() <= limit {
            let room = (limit + 1).saturating_sub(out.len());
            out.extend_from_slice(&avail[..take.min(room)]);
        }
        reader.consume(take);
        consumed += take;
        if done {
            return Ok(consumed);
        }
    }
}

fn extract_user_text(content: &Value) -> Option<String> {
    let text = match content.as_str() {
        Some(s) => s.to_owned(),
        None => extract_text_blocks(content)?,
    };
    Some(without_notes(text))
}

/// S18 L2b: a turn that went out with the owner's notes in front shows only what the owner typed, in the chat and in its
/// title. Only the block the app builds is cut (its exact opening, which the owner never sees, up to the first closing tag
/// the vault text cannot write): a `<thoth_notes>` the owner typed or pasted stays.
fn without_notes(text: String) -> String {
    use crate::codex::{HANDOFF_CLOSE, HANDOFF_OPEN, NOTES_CLOSE, NOTES_OPEN};
    // S18 L4 PR 3: the record of the talk before the chat moved here comes first, then the notes
    let text = match text.strip_prefix(HANDOFF_OPEN).and_then(|rest| rest.split_once(HANDOFF_CLOSE)) {
        Some((_, rest)) if rest.starts_with(NOTES_OPEN) => rest.to_owned(),
        Some((_, typed)) => return typed.strip_prefix('\n').unwrap_or(typed).to_owned(),
        None => text,
    };
    match text.strip_prefix(NOTES_OPEN).and_then(|rest| rest.split_once(NOTES_CLOSE)) {
        Some((_, typed)) => typed.strip_prefix('\n').unwrap_or(typed).to_owned(),
        None => text,
    }
}

/// The text of a `tool_result`'s content: a string, or the text blocks of a list
fn tool_result_text(content: &Value) -> String {
    match content.as_str() {
        Some(text) => text.to_owned(),
        None => extract_text_blocks(content).unwrap_or_default(),
    }
}

fn extract_assistant_text(content: &Value) -> Option<String> {
    extract_text_blocks(content)
}

fn extract_text_blocks(content: &Value) -> Option<String> {
    let arr = content.as_array()?;
    let mut parts = Vec::new();
    for block in arr {
        if block.get("type").and_then(Value::as_str) == Some("text")
            && let Some(text) = block.get("text").and_then(Value::as_str)
            && !text.is_empty()
        {
            parts.push(text);
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

fn first_title_line(text: &str) -> Option<String> {
    for line in text.lines() {
        let cleaned: String = line
            .chars()
            .filter(|&c| !crate::store::is_unsafe_title_char(c))
            .collect();
        let trimmed = cleaned.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.chars().take(MAX_TITLE_CHARS).collect());
        }
    }
    None
}

/// Parses an RFC3339 timestamp (`YYYY-MM-DDTHH:MM:SS(.frac)?(Z|±HH:MM)`) into Unix seconds.
pub(crate) fn parse_rfc3339_secs(s: &str) -> Option<i64> {
    if !s.is_ascii() {
        return None;
    }
    let b = s.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || (b[10] != b'T' && b[10] != b't')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let digits = |slice: &str| -> Option<i64> {
        if slice.is_empty() || !slice.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        slice.parse().ok()
    };
    let year = digits(&s[0..4])?;
    let month = digits(&s[5..7])?;
    let day = digits(&s[8..10])?;
    let hour = digits(&s[11..13])?;
    let min = digits(&s[14..16])?;
    let sec = digits(&s[17..19])?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    // Check timezone suffix: Z or ±HH:MM (skip optional fractional seconds)
    let mut i = 19;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == frac_start {
            return None;
        }
    }
    let offset_secs: i64 = match b.get(i) {
        Some(b'Z' | b'z') if i + 1 == b.len() => 0,
        Some(&sign @ (b'+' | b'-')) if i + 6 == b.len() && b[i + 3] == b':' => {
            let oh = digits(&s[i + 1..i + 3])?;
            let om = digits(&s[i + 4..i + 6])?;
            if oh > 23 || om > 59 {
                return None;
            }
            let total = oh * 3600 + om * 60;
            if sign == b'+' { total } else { -total }
        }
        _ => return None,
    };
    // Howard Hinnant's days_from_civil
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + min * 60 + sec - offset_secs)
}

/// Deletes only `<id>.jsonl` and exact `<id>.*` regular sidecar files via verified dirfd + `unlinkat`.
/// Missing directories or files are not an error. Refuses symlinks, directories, or wrong-owner files.
pub(crate) fn delete_session(data: &Path, account: &str, id: &str) -> Result<(), CodexError> {
    delete_session_for(data, account, None, id)
}

/// [`delete_session`] of a chat in `folder` (a folder chat), or of a text chat with none
pub(crate) fn delete_session_for(data: &Path, account: &str, folder: Option<&Path>, id: &str) -> Result<(), CodexError> {
    if !crate::codex::valid_id(id) {
        return Err(CodexError::BadId);
    }
    let Some(proj_dir) = open_project_dir_for(data, account, folder)? else {
        return Ok(());
    };
    // S37: CLI 2.1.358 also keeps a folder of the session's name (after a compaction). It goes first: when it cannot, the
    // session file is still there and the chat is not half deleted
    if let Some(session) = open_subdir(&proj_dir, id, None)? {
        empty_dir(&session)?;
        remove_entry(&proj_dir, id, libc::AT_REMOVEDIR)?;
    }
    let prefix = format!("{id}.");
    let names = matching_entries(&proj_dir, &prefix)?;
    for name in names {
        let c_name =
            CString::new(name).map_err(|_| CodexError::Unsafe("invalid session file name"))?;
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: proj_dir is a valid directory fd, c_name is NUL-terminated, st is valid memory.
        let rc = unsafe {
            libc::fstatat(
                proj_dir.as_raw_fd(),
                c_name.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if rc != 0 {
            if io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT) {
                continue;
            }
            return Err(CodexError::Unsafe("cannot inspect Claude session file"));
        }
        let ftype = st.st_mode & libc::S_IFMT;
        if ftype != libc::S_IFREG || st.st_uid != crate::codex::user_id() {
            return Err(CodexError::Unsafe("unsafe Claude session file"));
        }
        // SAFETY: verified regular file owned by current user inside verified directory fd.
        let urc = unsafe { libc::unlinkat(proj_dir.as_raw_fd(), c_name.as_ptr(), 0) };
        if urc != 0 && io::Error::last_os_error().raw_os_error() != Some(libc::ENOENT) {
            return Err(CodexError::Unsafe("could not delete Claude session file"));
        }
    }
    Ok(())
}

/// Removes everything in `dir`, through its descriptor: a symlink is removed itself, never followed
fn empty_dir(dir: &File) -> Result<(), CodexError> {
    for name in matching_entries(dir, "")? {
        if name == "." || name == ".." {
            continue;
        }
        // not a directory (a file, a symlink): removed as it is
        if remove_entry(dir, &name, 0).is_err() {
            let Some(sub) = open_subdir(dir, &name, None)? else { continue };
            empty_dir(&sub)?;
            remove_entry(dir, &name, libc::AT_REMOVEDIR)?;
        }
    }
    Ok(())
}

fn remove_entry(dir: &File, name: &str, flag: libc::c_int) -> Result<(), CodexError> {
    let c_name = CString::new(name).map_err(|_| CodexError::Unsafe("invalid session file name"))?;
    // SAFETY: dir is a valid directory fd and c_name is NUL-terminated.
    let rc = unsafe { libc::unlinkat(dir.as_raw_fd(), c_name.as_ptr(), flag) };
    if rc != 0 && io::Error::last_os_error().raw_os_error() != Some(libc::ENOENT) {
        return Err(CodexError::Unsafe("could not delete Claude session file"));
    }
    Ok(())
}

/// Lists entry names in `dir` starting with `prefix` via `dup` + `fdopendir` (bound to the verified FD).
fn matching_entries(dir: &File, prefix: &str) -> Result<Vec<String>, CodexError> {
    // SAFETY: dir is a valid open directory fd.
    let dup_fd = unsafe { libc::fcntl(dir.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
    if dup_fd < 0 {
        return Err(CodexError::Unsafe("cannot read Claude project directory"));
    }
    // SAFETY: dup_fd is an owned directory fd; fdopendir takes ownership on success.
    let dp = unsafe { libc::fdopendir(dup_fd) };
    if dp.is_null() {
        unsafe { libc::close(dup_fd) };
        return Err(CodexError::Unsafe("cannot read Claude project directory"));
    }
    struct DirGuard(*mut libc::DIR);
    impl Drop for DirGuard {
        fn drop(&mut self) {
            unsafe { libc::closedir(self.0) };
        }
    }
    let _guard = DirGuard(dp);
    let mut out = Vec::new();
    loop {
        // SAFETY: dp is an open DIR* owned by _guard.
        let entry = unsafe { libc::readdir(dp) };
        if entry.is_null() {
            break;
        }
        // SAFETY: d_name is NUL-terminated in dirent.
        let raw = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        if let Ok(name) = raw.to_str()
            && name.starts_with(prefix)
            && !name.contains('/')
        {
            out.push(name.to_owned());
        }
    }
    Ok(out)
}

/// The session file of a chat in `folder` for tests
#[cfg(test)]
pub(crate) fn test_folder_session_path(data: &Path, account: &str, folder: &Path, id: &str) -> PathBuf {
    data.join("accounts").join(account).join("projects").join(encode_cwd(folder).unwrap()).join(format!("{id}.jsonl"))
}

/// Returns the expected path to `<account>/projects/<encoded-cwd>/<id>.jsonl` for tests.
#[cfg(test)]
pub(crate) fn test_session_path(data: &Path, account: &str, id: &str) -> PathBuf {
    let cwd = crate::runtime::chat_cwd(data, account).unwrap();
    let encoded = encode_cwd(&cwd).unwrap();
    data.join("accounts")
        .join(account)
        .join("projects")
        .join(encoded)
        .join(format!("{id}.jsonl"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn a_session_is_saved_only_when_its_own_file_is_in_the_chats_folder() {
        static N: AtomicU64 = AtomicU64::new(0);
        let data = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("aw-session-saved-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _clean = Cleanup(data.clone()); // removed when the test ends, also when an assert fails
        std::fs::create_dir_all(&data).unwrap();
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700)).unwrap();
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        // no account folder at all, then the folder without the file: not saved
        assert!(!session_saved(&data, "default", None, id).unwrap());
        let path = test_session_path(&data, "default", id);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::set_permissions(path.parent().unwrap(), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!session_saved(&data, "default", None, id).unwrap());
        // another session's file does not count
        let other = path.with_file_name("11111111-89ab-cdef-0123-456789abcdef.jsonl");
        std::fs::write(&other, "{}\n").unwrap();
        std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(!session_saved(&data, "default", None, id).unwrap());
        std::fs::write(&path, "{}\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(session_saved(&data, "default", None, id).unwrap());
        // a link in place of the file is refused, never followed
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(session_saved(&data, "default", None, id).is_err());
        assert!(session_saved(&data, "default", None, "not-an-id").is_err());
        // a file over the reading limit is still saved (a long chat must keep resuming), but one that is not the owner's alone is not
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, "").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(MAX_SESSION_BYTES + 1).unwrap();
        assert!(session_saved(&data, "default", None, id).unwrap(), "over the limit");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(session_saved(&data, "default", None, id).is_err(), "readable by others");
        // a folder chat's file is in its own folder's directory, not the text chats'
        let folder = data.join("project");
        std::fs::create_dir_all(&folder).unwrap();
        let folder = std::fs::canonicalize(&folder).unwrap();
        assert!(!session_saved(&data, "default", Some(&folder), id).unwrap());
        let dir = data.join("accounts/default/projects").join(encode_cwd(&folder).unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!session_saved(&data, "default", Some(&folder), id).unwrap(), "the text chat's file does not count");
        let file = dir.join(format!("{id}.jsonl"));
        std::fs::write(&file, "{}\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(session_saved(&data, "default", Some(&folder), id).unwrap());
    }

    #[test]
    fn only_the_block_the_app_added_is_cut_from_what_the_owner_sees() {
        use crate::codex::{NOTES_CLOSE as CLOSE, NOTES_OPEN as OPEN};
        let block = format!("{OPEN}## Pasta\n> how to cook pasta\n{CLOSE}");
        let shown = |text: &str| extract_user_text(&serde_json::json!(text)).unwrap();
        // the app's block, a blank line, then what was typed
        assert_eq!(shown(&format!("{block}\nhello")), "hello");
        // a block typed or pasted by the owner is the owner's text, with or without a real block in front
        let pasted = "<thoth_notes>\nsecret plan\n</thoth_notes>\nwhat is this?";
        assert_eq!(shown(pasted), pasted);
        assert_eq!(shown(&format!("{block}\n{pasted}")), pasted, "only the first block is the app's");
        let fake_open = format!("<thoth_notes>\nNotes\n## x\n{CLOSE}\nhi");
        assert_eq!(shown(&fake_open), fake_open);
        // an opening with no closing is left as it is
        let open_only = format!("{OPEN}## x\nhi");
        assert_eq!(shown(&open_only), open_only);
    }

    #[test]
    fn the_record_of_an_earlier_engine_is_cut_before_the_notes_and_only_when_the_app_added_it() {
        use crate::codex::{HANDOFF_CLOSE, HANDOFF_OPEN, NOTES_CLOSE, NOTES_OPEN};
        let talk = format!("{HANDOFF_OPEN}User: hi\n{HANDOFF_CLOSE}");
        let notes = format!("{NOTES_OPEN}## Pasta\n{NOTES_CLOSE}");
        let shown = |text: &str| extract_user_text(&serde_json::json!(text)).unwrap();
        assert_eq!(shown(&format!("{talk}\nhello")), "hello");
        assert_eq!(shown(&format!("{talk}{notes}\nhello")), "hello");
        // a record or a notes block the owner typed stays, with or without a real one in front
        let pasted = "<thoth_handoff>\nUser: x\n</thoth_handoff>\nwhat is this?";
        assert_eq!(shown(pasted), pasted);
        assert_eq!(shown(&format!("{talk}\n{pasted}")), pasted);
        let typed_notes = "<thoth_notes>\nmine\n</thoth_notes>\nhi";
        assert_eq!(shown(&format!("{talk}\n{typed_notes}")), typed_notes);
        let open_only = format!("{HANDOFF_OPEN}User: hi\nhello");
        assert_eq!(shown(&open_only), open_only);
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "thoth-claude-storage-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&p).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        p
    }

    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_private(path: &Path, body: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::set_permissions(path.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(path, body).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }

    #[test]
    fn encode_cwd_matches_pinned_cli_short_and_long() {
        let short = Path::new("/Users/a/Library/Application Support/dev.hotaq/accounts/default/cwd");
        assert_eq!(
            encode_cwd(short).unwrap(),
            "-Users-a-Library-Application-Support-dev-hotaq-accounts-default-cwd"
        );
        let long = format!("/{}", "a/".repeat(120));
        let enc = encode_cwd(Path::new(&long)).unwrap();
        assert!(enc.len() > 201);
        assert_eq!(&enc[..200], &long.replace('/', "-")[..200]);
        assert_eq!(enc.as_bytes()[200], b'-');
    }

    #[test]
    fn parses_valid_session_skips_bad_and_non_text_lines() {
        let root = tmp_dir("parse");
        let _clean = Cleanup(root.clone());
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        let path = test_session_path(&root, "default", id);
        let body = [
            "not json at all",
            r#"{"type":"system","subtype":"init","timestamp":"2026-12-07T10:00:00Z"}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:00:01Z","message":{"role":"user","content":"  \u0007Hello\u202e world \nsecond line"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-07T10:00:05Z","message":{"role":"assistant","model":"claude-haiku-5-5","content":[{"type":"thinking","thinking":"secret"},{"type":"tool_use","name":"Bash"},{"type":"text","text":"Hi there!"}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:01:00Z","isSynthetic":true,"message":{"role":"user","content":[{"type":"text","text":"synthetic ignored"}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:02:00Z","message":{"role":"user","content":[{"type":"text","text":"Count to 1000"}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:02:01Z","isSynthetic":true,"message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:03:00Z","parent_tool_use_id":"tool_1","message":{"role":"user","content":"subagent ignored"}}"#,
        ]
        .join("\n");
        write_private(&path, &body);

        let saved = read_session(&root, "default", id).unwrap();
        assert_eq!(saved.info.chat, id);
        assert_eq!(saved.info.engine, EngineId::Claude);
        assert_eq!(saved.info.title, "Hello world");
        assert_eq!(saved.model, "claude-haiku-5-5");
        assert_eq!(saved.info.created_at, parse_rfc3339_secs("2026-12-07T10:00:01Z").unwrap());
        assert_eq!(saved.info.updated_at, parse_rfc3339_secs("2026-12-07T10:02:00Z").unwrap());
        assert_eq!(saved.turns.len(), 2);
        assert_eq!(saved.turns[0].status, "completed");
        assert_eq!(saved.turns[0].items.len(), 2);
        assert_eq!(saved.turns[0].items[1].text, "Hi there!");
        assert_eq!(saved.turns[1].status, "interrupted");
        assert_eq!(saved.turns[1].items.len(), 1);
        assert_eq!(saved.turns[1].items[0].text, "Count to 1000");
    }

    #[test]
    fn the_stop_marker_of_a_running_tool_never_comes_back_as_a_message_of_the_owner() {
        let root = tmp_dir("toolmarker");
        let _clean = Cleanup(root.clone());
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        let path = test_session_path(&root, "default", id);
        // the CLI writes this one without `isSynthetic`; a text of the owner that only contains it stays
        let body = [
            r#"{"type":"user","timestamp":"2026-12-07T10:00:01Z","message":{"role":"user","content":"Run sleep 120"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-07T10:00:05Z","message":{"role":"assistant","model":"claude-haiku-5-5","content":[{"type":"text","text":"Running it"}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:00:09Z","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:01:00Z","message":{"role":"user","content":"why does it say [Request interrupted by user for tool use]?"}}"#,
        ]
        .join("\n");
        write_private(&path, &body);
        let saved = read_session(&root, "default", id).unwrap();
        assert_eq!(saved.turns.len(), 2);
        assert_eq!(saved.turns[0].status, "interrupted");
        assert_eq!(saved.turns[0].items.len(), 2);
        assert_eq!(saved.turns[0].items[0].text, "Run sleep 120");
        assert_eq!(saved.turns[1].items[0].text, "why does it say [Request interrupted by user for tool use]?");
    }

    #[test]
    fn what_the_cli_writes_for_a_compaction_is_no_message_of_the_owner_and_never_the_title() {
        let root = tmp_dir("compacted");
        let _clean = Cleanup(root.clone());
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        let path = test_session_path(&root, "default", id);
        // the lines of a `/compact`: the caveat (`isMeta`), the command's wrapper, its output, the boundary, the summary (`isCompactSummary`)
        let body = [
            r#"{"type":"user","timestamp":"2026-12-07T10:00:01Z","message":{"role":"user","content":"What is 6 times 7?"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-07T10:00:05Z","message":{"role":"assistant","model":"claude-haiku-5-5","content":[{"type":"text","text":"42"}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:01:00Z","isMeta":true,"message":{"role":"user","content":"<local-command-caveat>Caveat: the messages below were generated by the user while running local commands.</local-command-caveat>"}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:01:00Z","message":{"role":"user","content":"<command-name>/compact</command-name>\n<command-message>compact</command-message>\n<command-args></command-args>"}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:01:01Z","message":{"role":"user","content":"<local-command-stdout></local-command-stdout>"}}"#,
            r#"{"type":"system","subtype":"compact_boundary","timestamp":"2026-12-07T10:01:02Z","compactMetadata":{"trigger":"manual","preTokens":2800}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:01:02Z","isCompactSummary":true,"isVisibleInTranscriptOnly":true,"message":{"role":"user","content":"This session is being continued from a previous conversation. Summary: 6 times 7 is 42."}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:02:00Z","message":{"role":"user","content":"and times 2? I typed <command-name> by accident"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-07T10:02:05Z","message":{"role":"assistant","model":"claude-haiku-5-5","content":[{"type":"text","text":"84"}]}}"#,
        ]
        .join("\n");
        write_private(&path, &body);
        let saved = read_session(&root, "default", id).unwrap();
        assert_eq!(saved.info.title, "What is 6 times 7?");
        let said: Vec<_> = saved.turns.iter().flat_map(|t| t.items.iter().map(|i| i.text.as_str())).collect();
        assert_eq!(said, ["What is 6 times 7?", "42", "and times 2? I typed <command-name> by accident", "84"]);
        // a chat whose first line is the wrapper has no title from it
        write_private(&path, &body.lines().skip(2).collect::<Vec<_>>().join("\n"));
        assert_eq!(read_session(&root, "default", id).unwrap().info.title, "and times 2? I typed <command-name> by accident");
    }

    #[test]
    fn a_message_the_cli_made_up_after_a_stop_is_no_answer_and_no_model_but_the_same_words_of_a_model_stay() {
        let root = tmp_dir("synthetic");
        let _clean = Cleanup(root.clone());
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        let path = test_session_path(&root, "default", id);
        // the CLI writes it with the model `<synthetic>` and no `isSynthetic`; a real answer with the same words stays
        let body = [
            r#"{"type":"user","timestamp":"2026-12-07T10:00:01Z","message":{"role":"user","content":"Run sleep 120"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-07T10:00:05Z","message":{"role":"assistant","model":"claude-haiku-5-5","content":[{"type":"tool_use","id":"tu1","name":"mcp__thoth__run_command","input":{"command":"sleep 120"}}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:00:09Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu1","is_error":true,"content":"The user doesn't want to proceed with this tool use. The tool use was rejected."}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:00:09Z","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-07T10:00:10Z","message":{"role":"assistant","model":"<synthetic>","content":[{"type":"text","text":"No response requested."}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-07T10:01:00Z","message":{"role":"user","content":"say it again"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-07T10:01:05Z","message":{"role":"assistant","model":"claude-haiku-5-5","content":[{"type":"text","text":"No response requested."}]}}"#,
        ]
        .join("\n");
        write_private(&path, &body);
        let saved = read_session(&root, "default", id).unwrap();
        assert_eq!(saved.turns.len(), 2);
        // the stopped turn has its question and its row, and no answer: the screen says the reply was not saved
        assert_eq!(saved.turns[0].status, "interrupted");
        assert_eq!(saved.turns[0].items.iter().map(|i| i.kind).collect::<Vec<_>>(), ["user", "step"]);
        assert!(saved.turns[0].items.iter().all(|i| i.text != "No response requested."));
        assert_eq!(saved.turns[1].status, "completed");
        assert_eq!(saved.turns[1].items[1].text, "No response requested.");
        assert_eq!(saved.model, "claude-haiku-5-5");
        // a chat of this kind alone does not get the made-up model as its model
        let only = [
            r#"{"type":"user","timestamp":"2026-12-07T10:00:01Z","message":{"role":"user","content":"hi"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-07T10:00:10Z","message":{"role":"assistant","model":"<synthetic>","content":[{"type":"text","text":"No response requested."}]}}"#,
        ]
        .join("\n");
        write_private(&path, &only);
        assert!(matches!(read_session(&root, "default", id), Err(CodexError::Protocol("Claude session model missing"))));
    }

    #[test]
    fn the_commands_of_a_chat_keep_their_rows_when_it_is_opened_again() {
        let root = tmp_dir("rows");
        let _clean = Cleanup(root.clone());
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        let path = test_session_path(&root, "default", id);
        let call = |n: u32, command: &str, extra: &str| {
            format!(r#"{{"type":"assistant","message":{{"role":"assistant","model":"claude-haiku-5-5","content":[{{"type":"tool_use","id":"tu{n}","name":"mcp__thoth__run_command","input":{{"command":"{command}"{extra}}}}}]}}}}"#)
        };
        let result = |n: u32, error: &str, content: &str| {
            format!(r#"{{"type":"user","message":{{"role":"user","content":[{{"tool_use_id":"tu{n}","type":"tool_result","content":{content}{error}}}]}}}}"#)
        };
        let body = [
            r#"{"type":"user","timestamp":"2026-12-07T10:00:01Z","message":{"role":"user","content":"do things"}}"#.to_owned(),
            // another tool of the CLI is not a command row
            r#"{"type":"assistant","message":{"role":"assistant","model":"claude-haiku-5-5","content":[{"type":"tool_use","id":"tu0","name":"Read","input":{"file_path":"a.txt"}}]}}"#.to_owned(),
            result(0, "", r#""secret file text""#),
            call(1, "ls", ""),
            result(1, "", r#"[{"type":"text","text":"a.txt\nb.txt\nexit 0"}]"#),
            call(2, "curl x", r#","cwd":"sub""#),
            result(2, r#","is_error":true"#, r#""curl: (6) no host\nexit 6""#),
            call(3, "node big.js", ""),
            result(3, r#","is_error":true"#, r#"[{"type":"text","text":"some\nstopped: timeout after 5 s"}]"#),
            call(4, "rm -rf x", ""),
            result(4, r#","is_error":true"#, r#""This command's folder is outside the chat's folder.""#),
            // no row on the screen: a Stop that came first, a call that nothing allowed, and a command with no text
            call(7, "sleep 1", ""),
            result(7, r#","is_error":true"#, r#""not run: stopped by the owner""#),
            call(10, "ls", ""),
            result(10, r#","is_error":true"#, r#""not run: no command can run now""#),
            call(11, "", ""),
            result(11, r#","is_error":true"#, r#""This request cannot be used.""#),
            // a row with its own code, and a command that printed a refusal of its own and then ran (the last line tells)
            call(8, "make", ""),
            result(8, r#","is_error":true"#, r#""not run: this turn has used its time for commands""#),
            call(12, "echo not run: x; false", ""),
            result(12, r#","is_error":true"#, r#""not run: x\nexit 1""#),
            call(5, "sleep 120", ""),
            result(5, r#","is_error":true"#, r#""The user doesn't want to proceed with this tool use. The tool use was rejected.""#),
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}"#.to_owned(),
            // a result with no command before it (or one seen twice) makes no row
            result(9, "", r#""x\nexit 0""#),
            result(1, "", r#""again\nexit 0""#),
            r#"{"type":"user","timestamp":"2026-12-07T10:05:00Z","message":{"role":"user","content":"next"}}"#.to_owned(),
            call(6, "echo hi", ""),
            result(6, "", r#""hi\nexit 0""#),
            r#"{"type":"assistant","message":{"role":"assistant","model":"claude-haiku-5-5","content":[{"type":"text","text":"Done"}]}}"#.to_owned(),
        ]
        .join("\n");
        write_private(&path, &body);
        let saved = read_session(&root, "default", id).unwrap();
        assert_eq!(saved.turns.len(), 2);
        let rows: Vec<_> = saved.turns[0].items.iter().filter_map(|i| i.step.as_ref()).collect();
        assert_eq!(saved.turns[0].items[0].kind, "user");
        assert_eq!(rows.len(), 7);
        let d = |n: usize, key: &str| rows[n].detail[key].clone();
        assert!(rows.iter().all(|r| r.kind == "command" && r.phase == "completed"));
        assert_eq!(rows.iter().map(|r| r.item.as_str()).collect::<Vec<_>>(), ["tu1", "tu2", "tu3", "tu4", "tu8", "tu12", "tu5"]);
        assert_eq!((d(0, "command"), d(0, "output"), d(0, "exitCode")), ("ls".into(), "a.txt\nb.txt".into(), 0.into()));
        assert_eq!(rows[0].status.as_deref(), Some("completed"));
        assert_eq!((d(1, "command"), d(1, "cwd"), d(1, "output"), d(1, "exitCode")), ("curl x".into(), "sub".into(), "curl: (6) no host".into(), 6.into()));
        assert_eq!(rows[1].status.as_deref(), Some("completed"));
        assert_eq!((rows[2].status.as_deref(), d(2, "output"), d(2, "exitCode")), (Some("failed"), "some".into(), serde_json::Value::Null));
        assert_eq!((rows[3].status.as_deref(), d(3, "why"), d(3, "command")), (Some("declined"), "command".into(), "rm -rf x".into()));
        assert_eq!((rows[4].status.as_deref(), d(4, "why")), (Some("declined"), "command_time".into()));
        assert_eq!((rows[5].status.as_deref(), d(5, "output"), d(5, "exitCode")), (Some("completed"), "not run: x".into(), 1.into()));
        assert_eq!((rows[6].status.as_deref(), d(6, "output"), d(6, "exitCode")), (Some("failed"), "".into(), serde_json::Value::Null));
        // the answers and the status are as before: the stopped turn has none, the next one does
        assert_eq!(saved.turns[0].status, "interrupted");
        assert!(saved.turns[0].items.iter().all(|i| i.kind != "answer"));
        assert_eq!(saved.turns[1].items.iter().map(|i| i.kind).collect::<Vec<_>>(), ["user", "step", "answer"]);
        assert_eq!(saved.turns[1].status, "completed");
        // the file read of the CLI's other tool and its text come back nowhere
        assert!(!format!("{:?}", saved.turns).contains("secret file text"));
    }

    #[test]
    fn refuses_missing_corrupt_huge_symlink_and_bad_model() {
        let root = tmp_dir("bad");
        let _clean = Cleanup(root.clone());
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        let path = test_session_path(&root, "default", id);

        // Missing
        assert_eq!(read_session(&root, "default", id).unwrap_err(), CodexError::Missing);

        // Corrupt (no valid user message)
        write_private(&path, "{broken\n{}\n");
        assert!(matches!(read_session(&root, "default", id), Err(CodexError::Protocol(_))));

        // Unsupported model
        write_private(
            &path,
            "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"hi\"}}\n\
             {\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"model\":\"gpt-99\",\"content\":[{\"type\":\"text\",\"text\":\"no\"}]}}\n",
        );
        assert!(matches!(read_session(&root, "default", id), Err(CodexError::Protocol(_))));

        // World-readable file (0644)
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(read_session(&root, "default", id), Err(CodexError::Unsafe(_))));
        fs::remove_file(&path).unwrap();

        // Huge file (> 16 MiB)
        let f = fs::OpenOptions::new().write(true).create_new(true).open(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        f.set_len(MAX_SESSION_BYTES + 1).unwrap();
        drop(f);
        assert!(matches!(read_session(&root, "default", id), Err(CodexError::Unsafe(_))));
        fs::remove_file(&path).unwrap();

        // Symlinked session file
        let target = root.join("secret.txt");
        fs::write(&target, "secret").unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        assert!(matches!(read_session(&root, "default", id), Err(CodexError::Unsafe(_))));
        // Delete refuses symlink without following or removing target
        assert!(matches!(delete_session(&root, "default", id), Err(CodexError::Unsafe(_))));
        assert!(target.exists());
    }

    #[test]
    fn delete_removes_only_matching_session_and_allows_missing() {
        let root = tmp_dir("del");
        let _clean = Cleanup(root.clone());
        let id1 = "01234567-89ab-cdef-0123-456789abcdef";
        let id2 = "11234567-89ab-cdef-0123-456789abcdef";
        let p1 = test_session_path(&root, "default", id1);
        let p1_sidecar = p1.with_extension("jsonl.lock");
        let p2 = test_session_path(&root, "default", id2);
        write_private(&p1, "a");
        write_private(&p1_sidecar, "b");
        write_private(&p2, "c");
        // S37: the folder CLI 2.1.358 keeps beside the file, with a link that points out of it
        let folder = p1.with_extension("");
        let calls = folder.join("subagents/model-calls");
        fs::create_dir_all(&calls).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        write_private(&calls.join("calls.jsonl.record"), "d");
        let outside = root.join("outside");
        fs::create_dir(&outside).unwrap();
        write_private(&outside.join("kept"), "e");
        std::os::unix::fs::symlink(&outside, folder.join("to-dir")).unwrap();
        std::os::unix::fs::symlink(outside.join("kept"), calls.join("to-file")).unwrap();

        // a file or a link where the folder should be: refused, and the session file stays
        let kept = folder.with_extension("kept");
        fs::rename(&folder, &kept).unwrap();
        for link in [false, true] {
            if link { std::os::unix::fs::symlink(&outside, &folder).unwrap() } else { write_private(&folder, "x") }
            assert!(matches!(delete_session(&root, "default", id1), Err(CodexError::Unsafe(_))));
            assert!(p1.exists() && p1_sidecar.exists() && outside.join("kept").exists());
            fs::remove_file(&folder).unwrap();
        }
        fs::rename(&kept, &folder).unwrap();

        delete_session(&root, "default", id1).unwrap();
        assert!(!p1.exists());
        assert!(!p1_sidecar.exists());
        assert!(!folder.exists());
        assert!(outside.join("kept").exists());
        assert!(p2.exists());

        // Missing file does not error
        delete_session(&root, "default", id1).unwrap();
    }

    #[test]
    fn parse_rfc3339_rejects_non_ascii_and_signed_digits_without_panicking() {
        for bad in [
            "2026-12-07T10:00:1éZ", // multi-byte UTF-8 straddling byte index 19
            "2026-12-07T10:00:00é",
            "2026-12-07T-9:00:00Z",
            "2026-12-07T10:-5:00Z",
            "2026-12-07T10:00:+5Z",
            "2026-12-07T10:00:00+-1:00",
            "2026-12-07T10:00:00+00:-1",
            "2026-12-07T10:00:00.Z",
            "-026-12-07T10:00:00Z",
        ] {
            assert_eq!(parse_rfc3339_secs(bad), None, "{bad}");
        }
        assert!(parse_rfc3339_secs("2026-12-07T10:00:01.250Z").is_some());
        assert!(parse_rfc3339_secs("2026-12-07T10:00:01+07:00").is_some());
    }
}

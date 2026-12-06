//! Transport under development. It is not yet used by the app.
use super::protocol::{Decoder, Message};
use crate::codex::CodexError;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::process::{Child, ChildStdin};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn send(stdin: &mut ChildStdin, line: &str, deadline: Instant) -> Result<(), CodexError> {
    let bytes = format!("{line}\n");
    let mut pending = bytes.as_bytes();
    while !pending.is_empty() {
        if Instant::now() >= deadline {
            return Err(CodexError::Timeout);
        }
        match stdin.write(pending) {
            Ok(0) => return Err(CodexError::ProcessDied),
            Ok(n) => pending = &pending[n..],
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => (),
            Err(_) => return Err(CodexError::ProcessDied),
        }
    }
    Ok(())
}

/// `child` must have its own process group, with stdin and stdout piped.
pub(super) fn turn(
    child: &mut Child,
    model: &str,
    cwd: std::path::PathBuf,
    session: &str,
    prompt: &str,
    timeout: Duration,
    mut on_text: impl FnMut(&str),
) -> Result<String, CodexError> {
    let pid = child.id() as libc::pid_t;
    if unsafe { libc::getpgid(pid) } != pid {
        let _ = child.kill();
        let _ = child.wait();
        return Err(CodexError::Unsafe("Claude process group missing"));
    }
    let result = (|| {
        let mut stdin = child
            .stdin
            .take()
            .ok_or(CodexError::Protocol("Claude stdin missing"))?;
        if prompt.len() > crate::codex::MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        let flags = unsafe { libc::fcntl(stdin.as_raw_fd(), libc::F_GETFL) };
        if flags < 0
            || unsafe { libc::fcntl(stdin.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) }
                < 0
        {
            return Err(CodexError::Protocol("Claude stdin unavailable"));
        }
        let deadline = Instant::now() + timeout;
        let stdout = child
            .stdout
            .take()
            .ok_or(CodexError::Protocol("Claude stdout missing"))?;
        let (tx, rx) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut bytes = Vec::new();
                let read = reader
                    .by_ref()
                    .take(1_048_577)
                    .read_until(b'\n', &mut bytes);
                match read {
                    Ok(0) => break,
                    Ok(n) if n <= 1_048_576 && bytes.last() == Some(&b'\n') => {
                        if tx.send(String::from_utf8(bytes).map_err(|_| ())).is_err() {
                            break;
                        }
                    }
                    _ => {
                        let _ = tx.send(Err(()));
                        break;
                    }
                }
            }
        });
        send(&mut stdin, &super::protocol::initialize(), deadline)?;
        let mut decoder = Decoder::new(model, cwd, session);
        let mut sent = false;
        loop {
            let remain = deadline
                .checked_duration_since(Instant::now())
                .ok_or(CodexError::Timeout)?;
            let line = match rx.recv_timeout(remain) {
                Ok(Ok(line)) => line,
                Ok(Err(())) => return Err(CodexError::Protocol("invalid Claude output")),
                Err(mpsc::RecvTimeoutError::Timeout) => return Err(CodexError::Timeout),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(CodexError::ProcessDied),
            };
            match decoder.read(&line)? {
                Message::ControlResponse { request_id, ok }
                    if !sent && request_id == "init" && ok =>
                {
                    send(
                        &mut stdin,
                        &super::protocol::user(prompt, session),
                        deadline,
                    )?;
                    sent = true;
                }
                Message::ControlResponse { .. } => {
                    return Err(CodexError::Protocol("unexpected Claude control response"));
                }
                Message::Init if sent => (),
                Message::Init => return Err(CodexError::Protocol("Claude init before prompt")),
                Message::Text(text) => on_text(&text),
                Message::Result(text) => return Ok(text),
                Message::Ignore => (),
            }
        }
    })();
    // This owned child is the group leader; remove its whole group on every exit path.
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
    result
}

#[cfg(target_os = "macos")]
pub(super) fn sandboxed_turn(
    data: &std::path::Path,
    account: &str,
    model: &str,
    session: &str,
    prompt: &str,
    timeout: Duration,
    on_text: impl FnMut(&str),
) -> Result<String, CodexError> {
    let mut process = crate::runtime::spawn_text(data, account, model, session)
        .map_err(|_| CodexError::Unsafe("Claude sandbox could not start"))?;
    let cwd = process
        .cwd()
        .map_err(|_| CodexError::Unsafe("Claude working directory unavailable"))?;
    turn(
        &mut process.child,
        model,
        cwd,
        session,
        prompt,
        timeout,
        on_text,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    #[test]
    fn blocked_prompt_write_times_out() {
        let cwd = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-gate.py");
        let mut child = Command::new("/usr/bin/python3")
            .arg(&fixture)
            .arg("stuck")
            .env("FAKE_CWD", &cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        let prompt = "\"".repeat(crate::codex::MAX_TEXT_BYTES);
        assert_eq!(
            turn(
                &mut child,
                "model-a",
                cwd,
                "01234567-89ab-cdef-0123-456789abcdef",
                &prompt,
                Duration::from_millis(500),
                |_| {}
            )
            .unwrap_err(),
            CodexError::Timeout
        );
    }

    #[test]
    fn fake_process_enforces_init_gate_and_shutdown() {
        let cwd = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-gate.py");
        for mode in ["ok", "tools", "missing", "early", "dead"] {
            let mut child = Command::new("/usr/bin/python3")
                .arg(&fixture)
                .arg(mode)
                .env("FAKE_CWD", &cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .unwrap();
            let mut pieces = Vec::new();
            let result = turn(
                &mut child,
                "model-a",
                cwd.clone(),
                "01234567-89ab-cdef-0123-456789abcdef",
                "hello",
                Duration::from_secs(2),
                |text| pieces.push(text.to_owned()),
            );
            if mode == "ok" {
                assert_eq!(result.unwrap(), "hello");
                assert_eq!(pieces, ["hello"]);
            } else {
                assert!(result.is_err(), "{mode}");
                assert!(pieces.is_empty(), "{mode}");
            }
        }
    }
}

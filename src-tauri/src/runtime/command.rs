//! S21 PR 3: runs ONE shell command under [`command_profile`](super::sandbox::command_profile) and reports how it ended.
//! Not wired to any chat yet (PR 4 puts it behind the `run_command` tool). What it does, from
//! `docs/stories/S21-claude-commands.md` §2-§4:
//! - a clean environment (nothing inherited), `/dev/null` for stdin, a private per-command temp that is always deleted;
//! - its own session (`setsid`, Security M2) so the group is the command's alone and nothing outside can be signalled;
//! - `RLIMIT_CORE` 0, `RLIMIT_FSIZE` (one file) and a modest `RLIMIT_NPROC` against a fork bomb;
//! - stdout and stderr in one pipe, read while the command runs (deltas to the caller), cut to head and tail for Claude;
//! - the end of the command is one of: exit, timeout, stopped by the owner, too much output, low free disk space; after
//!   every end the whole group is ended, also members left behind by a command that exited at once.
#![allow(dead_code)]

use super::sandbox::command_profile;
use std::fs::{self, DirBuilder, File};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::io::{AsRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// `command` in the tool schema: 1..16384 bytes
pub(crate) const MAX_COMMAND_BYTES: usize = 16384;
pub(crate) const DEFAULT_TIMEOUT_S: u64 = 120;
pub(crate) const MAX_TIMEOUT_S: u64 = 600;
/// What Claude gets of the output: the first 8 KiB and the last 24 KiB
pub(crate) const HEAD_BYTES: usize = 8 * 1024;
pub(crate) const TAIL_BYTES: usize = 24 * 1024;
/// More than this and the command is killed (`stopped: too much output`)
pub(crate) const MAX_OUTPUT_BYTES: u64 = 16 * 1024 * 1024;
/// Under this much free space (on the folder's volume or the temp's) a command is not started, and a running one is
/// stopped. Lead's ruling 2026-12-16: 2 GiB, not the team's 25 GB build rule (the Mac often has 24-28 GB free).
pub(crate) const MIN_FREE_BYTES: u64 = 2 << 30;
/// `RLIMIT_FSIZE`: one file of the command is at most this big (the watchdog guards the sum)
pub(crate) const MAX_FILE_BYTES: u64 = 1 << 30;
/// `RLIMIT_NPROC` is the number of the user's processes at the start plus this
pub(crate) const NPROC_MARGIN: u64 = 512;
/// The loop looks at the pipe, the stop flag and the clock this often
const TICK: Duration = Duration::from_millis(25);
/// One read pass takes at most this many bytes or this much time, then the loop looks at stop, the clock and the limits
const PASS_BYTES: usize = 1 << 20;
const PASS_TIME: Duration = Duration::from_millis(50);
/// What is still in the pipe after the command's group was ended is read for at most this long
const DRAIN_TIME: Duration = Duration::from_millis(500);

/// The limits of one command
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub timeout: Duration,
    pub max_output: u64,
    pub min_free: u64,
    pub max_file: u64,
    pub nproc_margin: u64,
}

impl Limits {
    pub(crate) fn new(timeout_s: u64) -> Self {
        Self {
            timeout: Duration::from_secs(timeout_s),
            max_output: MAX_OUTPUT_BYTES,
            min_free: MIN_FREE_BYTES,
            max_file: MAX_FILE_BYTES,
            nproc_margin: NPROC_MARGIN,
        }
    }
}

/// One command to run. `folder` is the chat's canonical folder; `cwd` must be inside it (judged again here, right
/// before the spawn, with real paths).
pub(crate) struct Request<'a> {
    pub home: &'a Path,
    pub data: &'a Path,
    pub account: &'a Path,
    pub folder: &'a Path,
    pub cwd: &'a Path,
    pub command: &'a str,
    pub limits: Limits,
}

/// How a command that ran ended
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    /// the shell's exit code; a command killed by signal N is 128+N, as a shell says it
    Exit(i32),
    /// Thoth ended it at the limit (seconds)
    Timeout(u64),
    Owner,
    TooMuchOutput,
    LowDisk,
}

impl End {
    /// The one status line the tool result ends with
    pub(crate) fn line(&self) -> String {
        match self {
            Self::Exit(code) => format!("exit {code}"),
            Self::Timeout(s) => format!("stopped: timeout after {s} s"),
            Self::Owner => "stopped: by the owner".to_owned(),
            Self::TooMuchOutput => "stopped: too much output".to_owned(),
            Self::LowDisk => "stopped: low disk space".to_owned(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Outcome {
    pub end: End,
    /// stdout and stderr together, cut head and tail ([`HEAD_BYTES`], [`TAIL_BYTES`]) with a marker in between
    pub output: String,
    /// every byte the command wrote
    pub output_bytes: u64,
    pub cut: bool,
    pub duration: Duration,
    /// the command's process group (its session leader's pid)
    pub group: libc::pid_t,
}

/// Which kind of "not run" it is, for the row on the screen (the web's `T.step.blockedWhy` code)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// a folder that is not the chat's, or is gone
    Folder,
    /// less free disk space than the floor
    Disk,
    /// anything else that stopped it before it began
    Other,
    /// the owner's Stop came first: the turn is ending, so there is no row for a command that never began
    Stopped,
}

/// The reasons that a "not run" has a why code for; the Claude history reads them back by these words (`engine/claude/mcp.rs`,
/// a test keeps the two in step)
pub(crate) const WHY_STOPPED: &str = "stopped by the owner";
pub(crate) const WHY_FOLDERS: [&str; 3] = ["the folder is not there", "the working folder is not there", "the working folder is not inside the chat's folder"];
pub(crate) const WHY_DISK: &str = "low disk space (";

/// The command was not run; the text is the why (it follows `not run: `)
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NotRun(pub String, pub Kind);

impl NotRun {
    pub(crate) fn line(&self) -> String {
        format!("not run: {}", self.0)
    }

    /// The why code of the declined row: one text on the screen for each. None: a Stop that came first shows no row
    pub(crate) fn why_code(&self) -> Option<&'static str> {
        match self.1 {
            Kind::Folder => Some("command"),
            Kind::Disk => Some("command_disk"),
            Kind::Other => Some("command_failed"),
            Kind::Stopped => None,
        }
    }
}

/// The room the floor asks for. Only a disk that is known to be low is the `Disk` kind (the screen says "less than 2 GB");
/// a disk that cannot be read is any other reason why the command could not start
pub(crate) fn floor(free: Option<u64>, needed: u64) -> Result<(), NotRun> {
    match free {
        Some(free) if free >= needed => Ok(()),
        Some(free) => Err(not_run_in(Kind::Disk, format!("{WHY_DISK}{} GiB free, {} GiB needed)", gib(free), gib(needed)))),
        None => Err(not_run("the free disk space cannot be read")),
    }
}

pub(crate) fn not_run(why: impl Into<String>) -> NotRun {
    NotRun(why.into(), Kind::Other)
}

fn not_run_in(kind: Kind, why: impl Into<String>) -> NotRun {
    NotRun(why.into(), kind)
}

/// The text for Claude (the output, then the status line) and whether it is an error (`isError`: any end but exit 0)
pub(crate) fn claude_result(outcome: &Result<Outcome, NotRun>) -> (String, bool) {
    match outcome {
        Ok(o) => {
            let line = o.end.line();
            let text = if o.output.is_empty() { line } else if o.output.ends_with('\n') { format!("{}{line}", o.output) } else { format!("{}\n{line}", o.output) };
            (text, o.end != End::Exit(0))
        }
        Err(n) => (n.line(), true),
    }
}

/// The clean environment of a command: `PATH` (the tool trees and the system, a folder missing on this Mac left out),
/// `HOME` and `TMPDIR` = the temp, `LANG`, `TERM=dumb`. Nothing else, and nothing inherited.
pub(crate) fn clean_env(tmp: &Path) -> Vec<(String, String)> {
    clean_env_with(tmp, Path::exists)
}

fn clean_env_with(tmp: &Path, exists: impl Fn(&Path) -> bool) -> Vec<(String, String)> {
    const PATH: [&str; 6] = ["/opt/homebrew/bin", "/opt/homebrew/sbin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin"];
    let mut dirs: Vec<&str> = PATH.iter().copied().filter(|d| exists(Path::new(d))).collect();
    if exists(Path::new("/sbin")) {
        dirs.push("/sbin");
    }
    let tmp = tmp.to_string_lossy().into_owned();
    vec![
        ("PATH".to_owned(), dirs.join(":")),
        ("HOME".to_owned(), tmp.clone()),
        ("TMPDIR".to_owned(), tmp),
        ("LANG".to_owned(), "en_US.UTF-8".to_owned()),
        ("TERM".to_owned(), "dumb".to_owned()),
    ]
}

// ---- the output: first 8 KiB, last 24 KiB, a count of the rest ----

#[derive(Default)]
struct Sink {
    head: Vec<u8>,
    tail: Vec<u8>,
    total: u64,
}

impl Sink {
    fn push(&mut self, bytes: &[u8]) {
        self.total += bytes.len() as u64;
        let room = HEAD_BYTES.saturating_sub(self.head.len()).min(bytes.len());
        let (head, rest) = bytes.split_at(room);
        self.head.extend_from_slice(head);
        self.tail.extend_from_slice(rest);
        if self.tail.len() > 2 * TAIL_BYTES {
            let cut = self.tail.len() - TAIL_BYTES;
            self.tail.drain(..cut);
        }
    }

    /// The text and whether bytes were left out
    fn text(&self) -> (String, bool) {
        let tail = &self.tail[self.tail.len().saturating_sub(TAIL_BYTES)..];
        let left = self.total - (self.head.len() + tail.len()) as u64;
        if left == 0 {
            let mut all = self.head.clone();
            all.extend_from_slice(tail);
            return (String::from_utf8_lossy(&all).into_owned(), false);
        }
        (format!("{}\n… {left} bytes left out …\n{}", String::from_utf8_lossy(&self.head), String::from_utf8_lossy(tail)), true)
    }
}

// ---- the per-command temp ----

/// `<data>/command-tmp/<random>`, mode 0700, deleted when this is dropped
struct Temp(PathBuf);

impl Temp {
    fn create(data: &Path) -> io::Result<Self> {
        let root = fs::canonicalize(data)?.join("command-tmp");
        match DirBuilder::new().mode(0o700).create(&root) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let meta = fs::symlink_metadata(&root)?;
                if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } {
                    return Err(io::Error::other("command-tmp is not a directory of ours"));
                }
                fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
            }
            Err(e) => return Err(e),
        }
        for _ in 0..8 {
            let mut bytes = [0u8; 8];
            File::open("/dev/urandom")?.read_exact(&mut bytes)?;
            let name: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            let dir = root.join(name);
            match DirBuilder::new().mode(0o700).create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("no free temp name"))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        force_remove(&self.0);
    }
}

/// Deletes a tree even when the command made a directory in it unreadable (links are never followed)
fn force_remove(path: &Path) {
    if fs::remove_dir_all(path).is_err() {
        make_writable(path);
        let _ = fs::remove_dir_all(path);
    }
}

fn make_writable(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    if !meta.is_dir() {
        return;
    }
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            make_writable(&entry.path());
        }
    }
}

/// At startup: deletes every command temp that an earlier run (a crash, a power cut) left behind
pub(crate) fn sweep(data: &Path) {
    let Ok(root) = fs::canonicalize(data).map(|d| d.join("command-tmp")) else { return };
    let Ok(entries) = fs::read_dir(&root) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => force_remove(&path),
            Ok(_) => {
                let _ = fs::remove_file(&path);
            }
            Err(_) => {}
        }
    }
}

// ---- limits and the free-space watchdog ----

fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: a plain C struct of integers: all zeros is a valid value.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a NUL-terminated path and `stat` is a valid out-pointer.
    (unsafe { libc::statvfs(c.as_ptr(), &raw mut stat) } == 0).then(|| u64::from(stat.f_bavail) * u64::from(stat.f_frsize))
}

/// How many processes the user runs now (macOS `proc_listpids`, `PROC_UID_ONLY`); 0 when that cannot be told
#[cfg(target_os = "macos")]
fn user_processes() -> u64 {
    const PROC_UID_ONLY: u32 = 5; // <libproc.h>
    // a real buffer: without one the call only estimates, and over-counts by half
    let mut pids = vec![0 as libc::pid_t; 16384];
    let size = libc::c_int::try_from(pids.len() * std::mem::size_of::<libc::pid_t>()).unwrap_or(0);
    // SAFETY: the buffer holds `size` bytes; the call writes at most that many.
    let bytes = unsafe { libc::proc_listpids(PROC_UID_ONLY, libc::geteuid(), pids.as_mut_ptr().cast(), size) };
    u64::try_from(bytes).unwrap_or(0) / std::mem::size_of::<libc::pid_t>() as u64
}

#[cfg(not(target_os = "macos"))]
fn user_processes() -> u64 {
    0
}

// ---- running ----

fn exit_code(status: std::process::ExitStatus) -> i32 {
    status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

/// Reads what the pipe holds now, but at most `PASS_BYTES` or `PASS_TIME` (several fast writers must not keep the loop
/// from its stop, timeout and limit checks); false once every writer has closed it
fn read_available(pipe: &mut File, sink: &mut Sink, on_output: &mut impl FnMut(&[u8])) -> bool {
    let mut buf = [0u8; 64 * 1024];
    let (begin, mut taken) = (Instant::now(), 0usize);
    loop {
        if taken >= PASS_BYTES || begin.elapsed() >= PASS_TIME {
            return true;
        }
        match pipe.read(&mut buf) {
            Ok(0) => return false,
            Ok(n) => {
                taken += n;
                sink.push(&buf[..n]);
                on_output(&buf[..n]);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return true,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
}

/// What is left in the pipe after the group was ended: passes until it is empty or closed, for `DRAIN_TIME` at most
/// (a survivor in its own session may still write)
fn drain(pipe: &mut File, sink: &mut Sink, on_output: &mut impl FnMut(&[u8])) {
    let until = Instant::now() + DRAIN_TIME;
    while Instant::now() < until {
        let before = sink.total;
        if !read_available(pipe, sink, on_output) || sink.total == before {
            return;
        }
    }
}

/// The `RLIMIT_NPROC` for a command: the user's processes now plus the margin; none when the count is unknown (the
/// command then does not run: a missing limit must not mean no limit)
fn nproc_limit(processes: u64, margin: u64) -> Option<u64> {
    (processes > 0).then(|| processes.saturating_add(margin))
}

/// Free space of `path`'s volume in GiB, as text for a message
fn gib(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1u64 << 30) as f64)
}

/// Waits up to `ms` for the pipe to have something to read (or be closed)
fn wait_readable(fd: i32, ms: i32) {
    let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd.
    unsafe { libc::poll(&raw mut p, 1, ms) };
}

fn spawn(req: &Request, profile: &str, tmp: &Path, cwd: &Path) -> io::Result<(Child, File)> {
    let (reader, writer) = io::pipe()?;
    let err = writer.try_clone()?;
    let limits = req.limits;
    let nproc = nproc_limit(user_processes(), limits.nproc_margin).ok_or_else(|| io::Error::other("the number of processes is unknown"))?;
    let mut cmd = Command::new("/usr/bin/sandbox-exec");
    cmd.args(["-p", profile, "/bin/sh", "-c", req.command])
        .current_dir(cwd)
        .env_clear()
        .envs(clean_env(tmp))
        .stdin(Stdio::null())
        .stdout(Stdio::from(writer))
        .stderr(Stdio::from(err));
    // SAFETY: only async-signal-safe calls (setsid, setrlimit) run between fork and exec.
    unsafe {
        cmd.pre_exec(move || {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            let set = |resource, value: u64| {
                let limit = libc::rlimit { rlim_cur: value as libc::rlim_t, rlim_max: value as libc::rlim_t };
                if libc::setrlimit(resource, &raw const limit) == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
            };
            set(libc::RLIMIT_CORE, 0)?;
            set(libc::RLIMIT_FSIZE, limits.max_file)?;
            set(libc::RLIMIT_NPROC, nproc)?;
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    drop(cmd); // closes our copies of the write end, so the pipe ends when the command's processes end
    let fd = OwnedFd::from(reader);
    // SAFETY: fcntl on a descriptor we own.
    unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    Ok((child, File::from(fd)))
}

/// Ends the whole group; the leader is not reaped yet when `pinned` (then its group id cannot be reused, so a plain
/// kill of the group is always ours)
fn end_group(group: libc::pid_t, pinned: bool) {
    crate::workspace::end_groups(&[group]);
    if pinned {
        // SAFETY: the leader is not reaped, so `group` is still our command's group.
        unsafe { libc::kill(-group, libc::SIGKILL) };
    }
}

/// Runs one command. `on_start` gets the command's process group as soon as it exists (so quit and release can end it);
/// `on_output` gets every piece of output as it is read. `stop` is the owner's stop button.
pub(crate) fn run(
    req: &Request,
    stop: &AtomicBool,
    on_start: impl FnOnce(libc::pid_t),
    mut on_output: impl FnMut(&[u8]),
) -> Result<Outcome, NotRun> {
    let seconds = req.limits.timeout.as_secs();
    if req.command.is_empty() || req.command.len() > MAX_COMMAND_BYTES || req.command.contains('\0') {
        return Err(not_run("the command is empty, too long or has a NUL byte"));
    }
    if !(1..=MAX_TIMEOUT_S).contains(&seconds) || req.limits.timeout.subsec_nanos() != 0 {
        return Err(not_run("the time limit is out of range"));
    }
    let folder = fs::canonicalize(req.folder).map_err(|_| not_run_in(Kind::Folder, WHY_FOLDERS[0]))?;
    let cwd = fs::canonicalize(req.cwd).map_err(|_| not_run_in(Kind::Folder, WHY_FOLDERS[1]))?;
    if !cwd.starts_with(&folder) || !fs::metadata(&cwd).is_ok_and(|m| m.is_dir()) {
        return Err(not_run_in(Kind::Folder, WHY_FOLDERS[2]));
    }
    if stop.load(Ordering::SeqCst) {
        return Err(not_run_in(Kind::Stopped, WHY_STOPPED));
    }
    let temp = Temp::create(req.data).map_err(|_| not_run("no private temp could be made"))?;
    // before the spawn: the folder's volume and the temp's both have the room the floor asks for
    for volume in [&folder, &temp.0] {
        floor(free_bytes(volume), req.limits.min_free)?;
    }
    let profile =
        command_profile(req.home, req.data, req.account, &temp.0, &folder).map_err(|e| not_run(format!("the sandbox cannot be built ({e})")))?;
    let (mut child, mut pipe) = spawn(req, &profile, &temp.0, &cwd).map_err(|e| not_run(format!("the command could not start ({e})")))?;
    let group = child.id() as libc::pid_t;
    on_start(group);
    let fd = pipe.as_raw_fd();
    let started = Instant::now();
    let mut sink = Sink::default();
    let mut open = true;
    let mut status = None;
    let end = loop {
        if open {
            wait_readable(fd, TICK.as_millis() as i32);
            open = read_available(&mut pipe, &mut sink, &mut on_output);
        } else {
            std::thread::sleep(TICK);
        }
        match child.try_wait() {
            Ok(Some(s)) => {
                status = Some(s);
                break End::Exit(exit_code(s));
            }
            Ok(None) => {}
            Err(_) => break End::Exit(-1),
        }
        if stop.load(Ordering::SeqCst) {
            break End::Owner;
        }
        if started.elapsed() >= req.limits.timeout {
            break End::Timeout(seconds);
        }
        if sink.total > req.limits.max_output {
            break End::TooMuchOutput;
        }
        // every pass, on the folder's volume and on the temp's (statvfs costs next to nothing)
        if [&folder, &temp.0].into_iter().any(|v| free_bytes(v).is_some_and(|free| free < req.limits.min_free)) {
            break End::LowDisk;
        }
    };
    // end the group first, then read what is left for a bounded time: a drain before the kill could never end while a
    // writer is still there
    if status.is_some() {
        end_group(group, false); // members the command left behind (a background `&`)
    } else {
        end_group(group, true);
        let _ = child.wait();
    }
    drain(&mut pipe, &mut sink, &mut on_output);
    let duration = started.elapsed();
    let (output, cut) = sink.text();
    drop(pipe);
    drop(temp);
    Ok(Outcome { end, output, output_bytes: sink.total, cut, duration, group })
}

#[cfg(test)]
mod pure_tests {
    use super::*;

    #[test]
    fn the_environment_is_short_and_clean() {
        let env = clean_env_with(Path::new("/tmp/t"), |_| true);
        let keys: Vec<&str> = env.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["PATH", "HOME", "TMPDIR", "LANG", "TERM"]);
        let get = |k: &str| env.iter().find(|(n, _)| n == k).unwrap().1.clone();
        assert_eq!(get("PATH"), "/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin");
        assert_eq!((get("HOME"), get("TMPDIR"), get("TERM")), ("/tmp/t".into(), "/tmp/t".into(), "dumb".into()));
        let missing = clean_env_with(Path::new("/tmp/t"), |p| !p.starts_with("/opt/homebrew") && p != Path::new("/usr/local/bin"));
        assert_eq!(missing[0].1, "/usr/bin:/bin:/usr/sbin:/sbin", "a folder missing on this Mac is left out");
    }

    #[test]
    fn the_output_keeps_head_and_tail_and_says_what_it_left_out() {
        let mut sink = Sink::default();
        sink.push(b"hello\n");
        assert_eq!(sink.text(), ("hello\n".to_owned(), false));
        let mut sink = Sink::default();
        let line = |i: usize| format!("{i:07}\n");
        for i in 0..40_000 {
            sink.push(line(i).as_bytes());
        }
        let (text, cut) = sink.text();
        assert!(cut);
        assert_eq!(sink.total, 320_000);
        assert!(text.starts_with("0000000\n0000001\n"), "the head is the start");
        assert!(text.ends_with("0039999\n"), "the tail is the end");
        let left = 320_000 - HEAD_BYTES - TAIL_BYTES;
        assert!(text.contains(&format!("\n… {left} bytes left out …\n")), "{}", &text[HEAD_BYTES - 20..HEAD_BYTES + 60]);
        assert!(text.len() < HEAD_BYTES + TAIL_BYTES + 64);
        // the same bytes in odd pieces cut the same way
        let mut odd = Sink::default();
        let all: Vec<u8> = (0..40_000).flat_map(|i| line(i).into_bytes()).collect();
        for piece in all.chunks(997) {
            odd.push(piece);
        }
        assert_eq!(odd.text(), (text, true));
    }

    #[test]
    fn the_status_lines_are_the_agreed_words() {
        assert_eq!(End::Exit(0).line(), "exit 0");
        assert_eq!(End::Exit(137).line(), "exit 137");
        assert_eq!(End::Timeout(5).line(), "stopped: timeout after 5 s");
        assert_eq!(End::Owner.line(), "stopped: by the owner");
        assert_eq!(End::TooMuchOutput.line(), "stopped: too much output");
        assert_eq!(End::LowDisk.line(), "stopped: low disk space");
        assert_eq!(not_run("bad").line(), "not run: bad");
        let outcome = |end, output: &str| Outcome { end, output: output.into(), output_bytes: 0, cut: false, duration: Duration::ZERO, group: 0 };
        assert_eq!(claude_result(&Ok(outcome(End::Exit(0), "hi\n"))), ("hi\nexit 0".to_owned(), false));
        assert_eq!(claude_result(&Ok(outcome(End::Exit(2), "oops"))), ("oops\nexit 2".to_owned(), true));
        assert_eq!(claude_result(&Ok(outcome(End::Exit(0), ""))), ("exit 0".to_owned(), false));
        assert_eq!(claude_result(&Ok(outcome(End::Timeout(3), "x\n"))), ("x\nstopped: timeout after 3 s".to_owned(), true));
        assert_eq!(claude_result(&Err(not_run("why"))), ("not run: why".to_owned(), true));
    }

    #[test]
    fn the_limits_are_the_agreed_numbers() {
        let l = Limits::new(120);
        assert_eq!((l.timeout, l.max_output, l.min_free), (Duration::from_secs(120), 16 * 1024 * 1024, 2 << 30));
        assert_eq!((HEAD_BYTES, TAIL_BYTES, MAX_COMMAND_BYTES, MAX_TIMEOUT_S, DEFAULT_TIMEOUT_S), (8192, 24576, 16384, 600, 120));
    }

    #[test]
    fn the_process_limit_fails_closed_when_the_count_is_unknown() {
        assert_eq!(nproc_limit(0, 512), None, "no count, no command");
        assert_eq!(nproc_limit(400, 512), Some(912));
        assert_eq!(nproc_limit(u64::MAX, 512), Some(u64::MAX));
        assert_eq!(gib(3 << 30), "3.0");
        assert_eq!(gib(1 << 29), "0.5");
    }

    /// a pipe whose writer end stays open in the test: like a survivor that holds the command's output pipe
    fn open_pipe() -> (File, std::io::PipeWriter) {
        let (reader, writer) = io::pipe().unwrap();
        let fd = OwnedFd::from(reader);
        // SAFETY: fcntl on a descriptor we own.
        unsafe {
            let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
            libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
        (File::from(fd), writer)
    }

    #[test]
    fn the_drain_returns_at_once_when_nothing_more_comes() {
        use std::io::Write;
        let (mut reader, mut writer) = open_pipe();
        writer.write_all(b"abc").unwrap();
        let (mut sink, mut seen) = (Sink::default(), Vec::new());
        let started = Instant::now();
        drain(&mut reader, &mut sink, &mut |b| seen.extend_from_slice(b));
        assert_eq!((sink.total, seen.as_slice()), (3, b"abc".as_slice()), "what was there is read");
        assert!(started.elapsed() < Duration::from_millis(200), "an idle pipe with an open writer is not waited for: {:?}", started.elapsed());
    }

    #[test]
    fn the_drain_keeps_reading_while_a_writer_writes_but_stops_at_its_deadline() {
        use std::io::Write;
        use std::sync::{atomic::AtomicBool, Arc};
        let (mut reader, mut writer) = open_pipe();
        let done = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&done);
        let thread = std::thread::spawn(move || {
            let chunk = [b'x'; 4096];
            while !flag.load(Ordering::SeqCst) {
                if writer.write_all(&chunk).is_err() {
                    break;
                }
            }
        });
        std::thread::sleep(Duration::from_millis(50));
        let mut sink = Sink::default();
        let started = Instant::now();
        // a slow listener (5 ms per piece) never lets the pipe run empty: only the deadline ends the drain
        drain(&mut reader, &mut sink, &mut |_| std::thread::sleep(Duration::from_millis(5)));
        let took = started.elapsed();
        done.store(true, Ordering::SeqCst);
        drop(reader); // a writer blocked on a full pipe gets an error and ends
        thread.join().unwrap();
        assert!(took >= DRAIN_TIME && took < DRAIN_TIME + Duration::from_millis(500), "the drain ends at its deadline: {took:?}");
        assert!(sink.total > 256 << 10, "and it read all the time until then: {} bytes", sink.total);
    }

    #[test]
    fn a_temp_is_private_and_goes_away_even_when_the_command_locked_it() {
        let data = std::env::temp_dir().join(format!("s21-temp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(&data).unwrap();
        let (a, b) = (Temp::create(&data).unwrap(), Temp::create(&data).unwrap());
        assert_ne!(a.0, b.0);
        for t in [&a, &b] {
            let mode = fs::metadata(&t.0).unwrap().mode() & 0o777;
            assert_eq!(mode, 0o700);
            assert_eq!(t.0.parent().unwrap().file_name().unwrap(), "command-tmp");
        }
        let root = a.0.parent().unwrap().to_path_buf();
        assert_eq!(fs::metadata(&root).unwrap().mode() & 0o777, 0o700);
        // a command that made a read-only directory with a file in it
        let locked = a.0.join("locked/inner");
        fs::create_dir_all(&locked).unwrap();
        fs::write(locked.join("f"), "x").unwrap();
        fs::set_permissions(a.0.join("locked/inner"), fs::Permissions::from_mode(0o000)).unwrap();
        fs::set_permissions(a.0.join("locked"), fs::Permissions::from_mode(0o500)).unwrap();
        let (pa, pb) = (a.0.clone(), b.0.clone());
        drop(a);
        assert!(!pa.exists(), "a locked tree is still deleted");
        assert!(pb.exists());
        // an earlier run left two of them behind (one of them locked): the sweep removes all
        fs::create_dir_all(root.join("old1/x")).unwrap();
        fs::create_dir_all(root.join("old2")).unwrap();
        fs::set_permissions(root.join("old1/x"), fs::Permissions::from_mode(0o000)).unwrap();
        fs::write(root.join("stray"), "x").unwrap();
        sweep(&data);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0, "everything under command-tmp is gone");
        drop(b);
        fs::remove_dir_all(&data).unwrap();
    }
}

/// Real `sandbox-exec` with small dummy programs (macOS only; the Linux CI skips them)
#[cfg(all(test, target_os = "macos"))]
mod sandbox_tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// The tests do not depend on how full this disk is: no floor, except in the tests of the floor itself
    fn lim(seconds: u64) -> Limits {
        Limits { min_free: 0, ..Limits::new(seconds) }
    }

    struct Tree {
        root: PathBuf,
    }

    impl Tree {
        fn new(name: &str) -> Self {
            let root = fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("s21c-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            for dir in ["home/Library/Application Support/app/acct", "home/proj/sub", "other"] {
                fs::create_dir_all(root.join(dir)).unwrap();
            }
            Self { root }
        }
        fn p(&self, rel: &str) -> PathBuf {
            self.root.join(rel)
        }
        fn data(&self) -> PathBuf {
            self.p("home/Library/Application Support/app")
        }
        /// Runs `command` in `cwd` (inside the folder `home/proj`) with `limits`
        fn go(&self, cwd: &str, command: &str, limits: Limits, stop: &AtomicBool) -> (Result<Outcome, NotRun>, Vec<u8>, Option<libc::pid_t>) {
            let (home, data, account) = (self.p("home"), self.data(), self.p("home/Library/Application Support/app/acct"));
            let (folder, cwd) = (self.p("home/proj"), self.p("home/proj").join(cwd));
            let req = Request { home: &home, data: &data, account: &account, folder: &folder, cwd: &cwd, command, limits };
            let (mut seen, mut group) = (Vec::new(), None);
            let outcome = run(&req, stop, |g| group = Some(g), |b| seen.extend_from_slice(b));
            (outcome, seen, group)
        }
        fn quick(&self, command: &str) -> Outcome {
            let (outcome, seen, _) = self.go("", command, lim(20), &AtomicBool::new(false));
            let outcome = outcome.unwrap();
            assert!(outcome.cut || String::from_utf8_lossy(&seen) == outcome.output, "the streamed bytes are the output");
            outcome
        }
        fn temps(&self) -> usize {
            fs::read_dir(self.data().join("command-tmp")).map(|d| d.count()).unwrap_or(0)
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            force_remove(&self.root);
        }
    }

    fn alive(pid: libc::pid_t) -> bool {
        // SAFETY: signal 0 only checks that the process exists.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    fn group_alive(group: libc::pid_t) -> bool {
        // SAFETY: signal 0 only checks that the group exists.
        unsafe { libc::kill(-group, 0) == 0 }
    }

    /// kills a stray process of a test when the test ends, also by a failed assertion
    struct Kill(libc::pid_t);
    impl Drop for Kill {
        fn drop(&mut self) {
            // SAFETY: a process this test started itself.
            unsafe { libc::kill(self.0, libc::SIGKILL) };
        }
    }

    #[test]
    fn exit_codes_and_output_are_reported() {
        let t = Tree::new("exit");
        let o = t.quick("echo out; echo err >&2; exit 7");
        assert_eq!(o.end, End::Exit(7));
        assert_eq!(o.output, "out\nerr\n", "stdout and stderr are one stream, in order");
        assert_eq!(claude_result(&Ok(o)), ("out\nerr\nexit 7".to_owned(), true));
        let o = t.quick("printf hello");
        assert_eq!((o.end, o.output.as_str()), (End::Exit(0), "hello"));
        assert_eq!(claude_result(&Ok(o)), ("hello\nexit 0".to_owned(), false));
        let o = t.quick("kill -9 $$");
        assert_eq!(o.end, End::Exit(137), "killed by signal 9 is 128+9, as a shell says it");
        let o = t.quick("sleep 30 & kill $!; wait $!; echo $?");
        assert!(o.output.ends_with("143\n"), "a command's own children can be signalled: {}", o.output);
        let o = t.quick("exit 0");
        assert_eq!(claude_result(&Ok(o)), ("exit 0".to_owned(), false));
        assert_eq!(t.temps(), 0, "every temp is gone");
    }

    #[test]
    fn the_environment_is_clean_and_stdin_is_empty() {
        let t = Tree::new("env");
        let o = t.quick("/usr/bin/env");
        let keys: std::collections::BTreeSet<&str> = o.output.lines().filter_map(|l| l.split('=').next()).collect();
        for key in &keys {
            assert!(["PATH", "HOME", "TMPDIR", "LANG", "TERM", "PWD", "SHLVL", "_", "OLDPWD"].contains(key), "unexpected variable {key}");
        }
        for key in ["PATH", "HOME", "TMPDIR", "LANG", "TERM"] {
            assert!(keys.contains(key), "{key} is set");
        }
        // none of the test process's own variables (CARGO*, USER, SHELL, ...) and not the real HOME
        let real_home = std::env::var("HOME").unwrap_or_default();
        assert!(!real_home.is_empty() && !o.output.contains(&real_home), "the real HOME is not in the environment");
        assert!(o.output.contains("TERM=dumb") && o.output.contains("LANG=en_US.UTF-8"));
        let home = o.output.lines().find_map(|l| l.strip_prefix("HOME=")).unwrap();
        let tmp = o.output.lines().find_map(|l| l.strip_prefix("TMPDIR=")).unwrap();
        assert_eq!(home, tmp, "HOME and TMPDIR are the same per-command temp");
        assert!(home.contains("/command-tmp/"), "{home}");
        assert!(o.output.lines().any(|l| l.starts_with("PATH=") && !l.contains(':') == false));
        let o = t.quick("cat; echo \"cat exit $?\"; read x; echo \"read exit $?\"; [ -t 0 ] && echo tty || echo no-tty");
        assert_eq!(o.output, "cat exit 0\nread exit 1\nno-tty\n", "stdin is /dev/null");
        let o = t.quick("ulimit -Hc; ulimit -c; ulimit -f");
        let mut lines = o.output.lines();
        assert_eq!(lines.next(), Some("0"), "no core files, and the command cannot raise it again (hard limit)");
        assert_eq!(lines.next(), Some("0"), "no core files");
        assert_eq!(lines.next(), Some("1048576"), "one file at most 1 GiB (the shell counts in KiB)");
        assert_eq!(t.quick("pwd").output.trim_end(), t.p("home/proj").to_str().unwrap());
        assert_eq!(t.temps(), 0);
    }

    #[test]
    fn a_working_folder_is_judged_and_a_bad_request_never_runs() {
        let t = Tree::new("refuse");
        let stop = AtomicBool::new(false);
        let marker = t.p("home/proj/ran");
        let touch = format!("touch '{}'", marker.display());
        let go = |cwd: &str, cmd: &str| t.go(cwd, cmd, lim(10), &stop).0;
        assert_eq!(t.go("sub", "pwd", lim(10), &stop).0.unwrap().output.trim_end(), t.p("home/proj/sub").to_str().unwrap());
        for cwd in ["..", "../../other", "sub/../..", "missing"] {
            let r = go(cwd, &touch);
            assert!(r.as_ref().is_err_and(|n| n.0.contains("working folder")), "{cwd}: {r:?}");
        }
        std::os::unix::fs::symlink(t.p("other"), t.p("home/proj/link")).unwrap();
        let r = go("link", &touch);
        assert!(r.is_err(), "a link out of the folder is refused by its real path: {r:?}");
        assert!(go("", "").is_err() && go("", &"x".repeat(MAX_COMMAND_BYTES + 1)).is_err() && go("", "echo a\0b").is_err());
        assert!(t.go("", &touch, lim(0), &stop).0.is_err() && t.go("", &touch, lim(601), &stop).0.is_err());
        assert!(go("", &"x".repeat(MAX_COMMAND_BYTES)).is_ok(), "the longest allowed command runs (and fails to find itself)");
        let stopped = AtomicBool::new(true);
        assert!(t.go("", &touch, lim(10), &stopped).0.is_err(), "a stop that came first runs nothing");
        // a folder that is not safe gives an error from the profile, never a weaker run
        let (home, data, account) = (t.p("home"), t.data(), t.p("home/Library/Application Support/app/acct"));
        let inside = t.data().join("inside");
        fs::create_dir_all(&inside).unwrap();
        let req = Request { home: &home, data: &data, account: &account, folder: &inside, cwd: &inside, command: &touch, limits: lim(5) };
        let r = run(&req, &stop, |_| {}, |_| {});
        assert!(r.is_err_and(|n| n.0.contains("sandbox")), "a folder inside the data dir is refused");
        assert!(!marker.exists() && !inside.join("ran").exists(), "nothing ran");
        assert_eq!(t.temps(), 0, "a refused command leaves no temp");
    }

    #[test]
    fn output_is_streamed_while_the_command_runs_and_cut_for_claude() {
        let t = Tree::new("stream");
        let stop = AtomicBool::new(false);
        let (home, data, account) = (t.p("home"), t.data(), t.p("home/Library/Application Support/app/acct"));
        let folder = t.p("home/proj");
        let req = Request { home: &home, data: &data, account: &account, folder: &folder, cwd: &folder, command: "echo one; sleep 1; echo two", limits: lim(10) };
        let pieces: Arc<Mutex<Vec<(Instant, String)>>> = Arc::default();
        let sink = Arc::clone(&pieces);
        let o = run(&req, &stop, |_| {}, move |b| sink.lock().unwrap().push((Instant::now(), String::from_utf8_lossy(b).into_owned()))).unwrap();
        let pieces = pieces.lock().unwrap();
        assert_eq!(pieces.iter().map(|p| p.1.as_str()).collect::<String>(), "one\ntwo\n");
        let first = pieces[0].0;
        assert!(first + Duration::from_millis(700) < Instant::now() - Duration::from_millis(0) && o.duration >= Duration::from_secs(1));
        assert!(pieces.last().unwrap().0 - first >= Duration::from_millis(700), "`one` arrived about a second before `two`");
        // 100 KB: Claude gets the head and the tail and a marker, the screen sees all of it
        let (r, seen, _) = t.go("", "i=0; while [ $i -lt 12500 ]; do echo \"line-$i-xxxxxx\"; i=$((i+1)); done", lim(30), &stop);
        let o = r.unwrap();
        assert_eq!(o.end, End::Exit(0));
        assert!(o.cut && o.output_bytes == seen.len() as u64 && seen.len() > 100_000);
        assert!(o.output.starts_with("line-0-xxxxxx\n") && o.output.ends_with("line-12499-xxxxxx\n"));
        let left = o.output_bytes as usize - HEAD_BYTES - TAIL_BYTES;
        assert!(o.output.contains(&format!("… {left} bytes left out …")), "marker names the bytes left out");
    }

    #[test]
    fn a_command_over_the_time_limit_is_ended_with_its_group() {
        let t = Tree::new("time");
        let started = Instant::now();
        let (r, _, group) = t.go("", "echo before; sleep 300 & sleep 300", lim(1), &AtomicBool::new(false));
        let o = r.unwrap();
        assert_eq!(o.end, End::Timeout(1));
        assert!(started.elapsed() < Duration::from_secs(5), "ended at the limit, not at the end of the sleeps");
        assert_eq!(o.output, "before\n");
        assert_eq!(claude_result(&Ok(o)), ("before\nstopped: timeout after 1 s".to_owned(), true));
        assert!(!group_alive(group.unwrap()), "no member of the group is left (the background sleep too)");
        assert_eq!(t.temps(), 0);
    }

    #[test]
    fn the_owner_can_stop_a_command() {
        let t = Tree::new("stop");
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let helper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            flag.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let (r, _, group) = t.go("", "echo going; sleep 300 & sleep 300", lim(60), &stop);
        helper.join().unwrap();
        let o = r.unwrap();
        assert_eq!(o.end, End::Owner);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(claude_result(&Ok(o)), ("going\nstopped: by the owner".to_owned(), true));
        assert!(!group_alive(group.unwrap()));
        assert_eq!(t.temps(), 0);
    }

    #[test]
    fn too_much_output_ends_the_command_and_limits_hold() {
        let t = Tree::new("limits");
        let stop = AtomicBool::new(false);
        let small = Limits { max_output: 1 << 20, ..lim(60) };
        let started = Instant::now();
        let (r, _, group) = t.go("", "yes", small, &stop);
        let o = r.unwrap();
        assert_eq!(o.end, End::TooMuchOutput);
        assert!(o.output_bytes > 1 << 20 && o.cut);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(!group_alive(group.unwrap()), "`yes` is gone");
        assert_eq!(MAX_OUTPUT_BYTES, 16 << 20, "the real limit is 16 MiB");
        // a floor of zero never stops anything
        assert_eq!(t.go("", "sleep 1", lim(60), &stop).0.unwrap().end, End::Exit(0));
        // one file at most 1 GiB: a smaller cap makes the write fail
        let tiny = Limits { max_file: 1 << 20, ..lim(60) };
        let o = t.go("", "dd if=/dev/zero of=big bs=1048576 count=4 2>&1; echo done", tiny, &stop).0.unwrap();
        assert!(fs::metadata(t.p("home/proj/big")).unwrap().len() <= 1 << 20, "RLIMIT_FSIZE holds one file at the cap: {}", o.output);
        assert_eq!(t.temps(), 0);
    }

    fn free_of(path: &Path) -> u64 {
        free_bytes(path).unwrap()
    }

    /// The row of a command that was not run has one of three why codes (S21 PR 5/7): the disk, a folder that is not the
    /// chat's, and anything else that kept it from starting. A Stop that came first has none (no row), and a disk that
    /// cannot be read is not "less than 2 GB"
    #[test]
    fn a_command_that_was_not_run_has_a_why_code_for_the_disk_the_folder_and_the_rest() {
        let t = Tree::new("why-codes");
        let stop = AtomicBool::new(false);
        let code = |cwd: &str, command: &str, limits: Limits| t.go(cwd, command, limits, &stop).0.err().and_then(|e| e.why_code());
        assert_eq!(code("", "echo hi", Limits { min_free: u64::MAX, ..lim(60) }), Some("command_disk"));
        // a working folder above the chat's folder
        assert_eq!(code("..", "echo hi", lim(60)), Some("command"));
        // a command that does not fit
        assert_eq!(code("", "", lim(60)), Some("command_failed"));
        // a stop before the start: nothing began and the turn is ending, so there is no row to show
        let (stopped, _, group) = t.go("", "echo hi > ran.txt", lim(60), &AtomicBool::new(true));
        let stopped = stopped.err().unwrap();
        assert_eq!((stopped.line(), stopped.why_code(), group), ("not run: stopped by the owner".to_owned(), None, None));
        assert!(!t.p("home/proj/ran.txt").exists());
        assert_eq!(not_run("x").why_code(), Some("command_failed"));
        // the floor: low is the disk's why, unreadable is not
        assert_eq!(floor(Some(5), 5), Ok(()));
        assert_eq!(floor(Some(4), 5).unwrap_err().why_code(), Some("command_disk"));
        let unreadable = floor(None, 5).unwrap_err();
        assert_eq!((unreadable.line(), unreadable.why_code()), ("not run: the free disk space cannot be read".to_owned(), Some("command_failed")));
    }

    #[test]
    fn a_command_is_not_started_without_the_room_the_floor_asks_for() {
        let t = Tree::new("floor");
        let high = Limits { min_free: u64::MAX, ..lim(60) };
        let started = Instant::now();
        let (r, _, group) = t.go("", "echo hi > ran.txt; sleep 300", high, &AtomicBool::new(false));
        let line = claude_result(&r).0;
        assert!(r.is_err() && group.is_none(), "refused before the spawn: {line}");
        assert!(line.starts_with("not run: low disk space (") && line.contains(" GiB free, ") && line.contains(" GiB needed)"), "{line}");
        assert!(!t.p("home/proj/ran.txt").exists() && started.elapsed() < Duration::from_secs(2));
        assert_eq!(t.temps(), 0, "a refused command leaves no temp");
        // the real floor is 2 GiB: a disk with room runs the command
        assert_eq!(MIN_FREE_BYTES, 2 << 30);
        if free_of(&t.p("home/proj")) > MIN_FREE_BYTES + (1 << 30) {
            let ok = t.go("", "echo ok", Limits::new(20), &AtomicBool::new(false)).0.unwrap();
            assert_eq!((ok.end, ok.output.as_str()), (End::Exit(0), "ok\n"));
        }
    }

    #[test]
    fn a_command_that_fills_the_disk_is_stopped_by_the_watchdog() {
        let t = Tree::new("fill");
        // the floor is 300 MiB under what is free now; the command writes up to 900 MiB (under the 1 GiB file limit)
        let free = free_of(&t.p("home/proj"));
        let limits = Limits { min_free: free - (300 << 20), ..lim(60) };
        let started = Instant::now();
        let (r, _, group) = t.go("", "dd if=/dev/zero of=big bs=1048576 count=900 2>/dev/null; echo finished", limits, &AtomicBool::new(false));
        let o = r.unwrap();
        assert_eq!(o.end, End::LowDisk, "{}", o.output);
        assert!(!o.output.contains("finished"));
        let written = fs::metadata(t.p("home/proj/big")).map(|m| m.len()).unwrap_or(0);
        assert!(written < 700 << 20, "stopped well before the end: {} MiB", written >> 20);
        assert!(started.elapsed() < Duration::from_secs(20) && !group_alive(group.unwrap()));
        assert_eq!(t.temps(), 0);
    }

    const WRITERS: &str = "yes & yes & yes & yes & yes & yes & yes & yes &";

    #[test]
    fn several_fast_writers_cannot_hold_the_loop_from_the_clock() {
        let t = Tree::new("fast-time");
        let started = Instant::now();
        // no output limit in the way: only the clock can end it
        let limits = Limits { max_output: u64::MAX, ..lim(2) };
        let (r, _, group) = t.go("", &format!("{WRITERS} sleep 300"), limits, &AtomicBool::new(false));
        let o = r.unwrap();
        assert_eq!(o.end, End::Timeout(2));
        assert!(started.elapsed() < Duration::from_secs(8), "{:?}", started.elapsed());
        assert!(o.output_bytes > 1 << 20 && !group_alive(group.unwrap()));
        assert_eq!(t.temps(), 0);
    }

    #[test]
    fn several_fast_writers_cannot_hold_the_loop_from_the_stop_button() {
        let t = Tree::new("fast-stop");
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let helper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            flag.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let limits = Limits { max_output: u64::MAX, ..lim(60) };
        let (r, _, group) = t.go("", &format!("{WRITERS} sleep 300"), limits, &stop);
        helper.join().unwrap();
        assert_eq!(r.unwrap().end, End::Owner);
        assert!(started.elapsed() < Duration::from_secs(8), "{:?}", started.elapsed());
        assert!(!group_alive(group.unwrap()));
    }

    #[test]
    fn several_fast_writers_hit_the_output_limit_and_a_finished_command_is_not_waited_for() {
        let t = Tree::new("fast-limit");
        let started = Instant::now();
        let (r, _, group) = t.go("", &format!("{WRITERS} sleep 300"), lim(60), &AtomicBool::new(false));
        let o = r.unwrap();
        assert_eq!(o.end, End::TooMuchOutput);
        assert!(o.output_bytes > MAX_OUTPUT_BYTES && started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
        assert!(!group_alive(group.unwrap()));
        // the shell is gone at once, its writers are not: the group is ended first, the drain after it has a deadline
        let started = Instant::now();
        let (r, _, group) = t.go("", &format!("{WRITERS} exit 0"), lim(60), &AtomicBool::new(false));
        let o = r.unwrap();
        assert_eq!(o.end, End::Exit(0));
        assert!(started.elapsed() < Duration::from_secs(5), "the run is over soon after the command: {:?}", started.elapsed());
        assert!(!group_alive(group.unwrap()), "the writers are ended");
        assert_eq!(t.temps(), 0);
    }

    #[test]
    fn a_slow_listener_cannot_hold_the_loop_either() {
        let t = Tree::new("slow-listener");
        let (home, data, account) = (t.p("home"), t.data(), t.p("home/Library/Application Support/app/acct"));
        let folder = t.p("home/proj");
        let limits = Limits { max_output: u64::MAX, ..lim(2) };
        let req = Request { home: &home, data: &data, account: &account, folder: &folder, cwd: &folder, command: "yes", limits };
        let started = Instant::now();
        // the screen takes 20 ms for every piece; `yes` always has more
        let o = run(&req, &AtomicBool::new(false), |_| {}, |_| std::thread::sleep(Duration::from_millis(20))).unwrap();
        assert_eq!(o.end, End::Timeout(2));
        assert!(started.elapsed() < Duration::from_secs(6), "{:?}", started.elapsed());
        assert_eq!(t.temps(), 0);
    }

    #[test]
    fn a_fork_bomb_runs_out_of_processes_and_the_group_is_ended() {
        let t = Tree::new("nproc");
        let limits = Limits { nproc_margin: 48, ..lim(8) };
        let script = "i=0; while [ $i -lt 150 ]; do sleep 30 & i=$((i+1)); done; echo launched; wait";
        let started = Instant::now();
        let (r, _, group) = t.go("", script, limits, &AtomicBool::new(false));
        let o = r.unwrap();
        assert!(o.output.contains("Resource temporarily unavailable") || o.output.contains("retry"), "the shell ran out of processes: {}", o.output);
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
        assert!(!group_alive(group.unwrap()), "every sleep is gone");
        assert!(user_processes() > 0);
    }

    #[test]
    fn a_command_cannot_signal_or_join_a_process_outside_its_session() {
        let t = Tree::new("signal");
        // a process of the test's own session and group: like Thoth's other processes
        let decoy = Command::new("/bin/sleep").arg("120").process_group(0).spawn().unwrap();
        let decoy_pid = decoy.id() as libc::pid_t;
        let _clean = Kill(decoy_pid);
        // SAFETY: reads the decoy's group and session.
        let (decoy_group, my_sid) = unsafe { (libc::getpgid(decoy_pid), libc::getsid(0)) };
        assert_eq!(decoy_group, decoy_pid);
        let script = format!(
            "perl -e 'exit(setpgrp(0, {decoy_pid}) ? 0 : 1)'; echo join=$?; kill -9 {decoy_pid}; echo kill=$?; kill -9 -{decoy_pid}; echo killgroup=$?; perl -e 'exit(setpgrp({decoy_pid}, $$) ? 0 : 1)'; echo pull=$?; echo mypid=$$; perl -e 'print getpgrp(0)'"
        );
        let (r, _, group) = t.go("", &script, lim(20), &AtomicBool::new(false));
        let o = r.unwrap();
        let said = |k: &str| o.output.lines().find_map(|l| l.strip_prefix(k)).unwrap_or_else(|| panic!("{k} missing in {}", o.output)).to_owned();
        assert_eq!(said("join="), "1", "joining another group fails: {}", o.output);
        assert_ne!(said("kill="), "0", "no signal to a process outside: {}", o.output);
        assert_ne!(said("killgroup="), "0");
        assert_eq!(said("pull="), "1", "no pulling another process into the command's group");
        let pid: libc::pid_t = said("mypid=").parse().unwrap();
        assert_eq!(group, Some(pid), "the command's group is its own pid: setsid");
        assert!(o.output.ends_with(&pid.to_string()), "getpgrp is its own pid");
        assert_ne!(unsafe { libc::getsid(0) }, 0);
        assert!(alive(decoy_pid), "the decoy is untouched");
        assert_eq!(unsafe { libc::getpgid(decoy_pid) }, decoy_pid, "and still in its own group");
        let _ = my_sid;
    }

    #[test]
    fn what_a_command_leaves_behind_is_ended_with_the_group() {
        let t = Tree::new("group");
        let stop = AtomicBool::new(false);
        // the shell exits at once; a background sleep is still there and holds the output pipe
        let started = Instant::now();
        let (r, _, group) = t.go("", "sleep 300 & echo $! > bg.pid; echo parent-done", lim(30), &stop);
        let o = r.unwrap();
        assert_eq!(o.end, End::Exit(0));
        assert_eq!(o.output, "parent-done\n");
        assert!(started.elapsed() < Duration::from_secs(5), "the run does not wait for the background sleep");
        let bg: libc::pid_t = fs::read_to_string(t.p("home/proj/bg.pid")).unwrap().trim().parse().unwrap();
        assert!(!alive(bg) && !group_alive(group.unwrap()), "the background process is ended");
        // a command that ends by timeout with a grandchild
        let (r, _, group) = t.go("", "(sleep 300 & echo $! > bg2.pid; sleep 300) & sleep 300", lim(1), &stop);
        assert_eq!(r.unwrap().end, End::Timeout(1));
        let bg: libc::pid_t = fs::read_to_string(t.p("home/proj/bg2.pid")).unwrap().trim().parse().unwrap();
        assert!(!alive(bg) && !group_alive(group.unwrap()));
        assert_eq!(t.temps(), 0);
    }

    #[test]
    fn a_daemon_that_leaves_by_setsid_survives_the_group_but_not_the_wait() {
        // the accepted residual (story §4): the run still comes back at once, and the survivor stays in the sandbox
        let t = Tree::new("daemon");
        let started = Instant::now();
        let script = "perl -MPOSIX -e 'if (fork() == 0) { POSIX::setsid(); open(F, \">\", \"esc.pid\"); print F $$; close(F); exec(\"sleep\", \"300\"); } sleep 1'";
        let (r, _, _) = t.go("", script, lim(30), &AtomicBool::new(false));
        let escaped: libc::pid_t = fs::read_to_string(t.p("home/proj/esc.pid")).unwrap().trim().parse().unwrap();
        let _clean = Kill(escaped);
        assert_eq!(r.unwrap().end, End::Exit(0));
        assert!(started.elapsed() < Duration::from_secs(6), "the open pipe of the survivor does not hold the run");
        assert!(alive(escaped), "a process in its own session is out of reach of the group kill (accepted residual)");
        assert_eq!(t.temps(), 0, "the temp is deleted all the same");
    }

    /// S27 G1: a command cannot read the MCP secret files, as a file, by listing the folder or by searching the data folder
    #[test]
    fn a_command_cannot_read_the_mcp_secret_store() {
        let t = Tree::new("mcp-secrets");
        let store = t.data().join("mcp-secrets");
        fs::create_dir_all(&store).unwrap();
        fs::write(store.join("s.json"), "{\"TOKEN\": \"s3cr3t-s27\"}").unwrap();
        let o = t.quick(&format!("cat '{0}/s.json' 2>&1; echo \"cat $?\"; ls '{0}' 2>&1; echo \"ls $?\"; grep -r s3cr3t-s27 '{1}' 2>&1; echo \"grep $?\"", store.display(), t.data().display()));
        assert!(!o.output.contains("s3cr3t-s27"), "{}", o.output);
        for want in ["cat 1", "ls 1"] {
            assert!(o.output.contains(want), "{want} in {}", o.output);
        }
    }

    #[test]
    fn the_command_is_in_the_sandbox() {
        let t = Tree::new("walls");
        let secret = t.p("other/secret.txt");
        fs::write(&secret, "s3cret").unwrap();
        let o = t.quick(&format!("cat '{}' 2>&1; echo \"read $?\"; echo x > '{}/new' 2>&1; echo \"write $?\"; echo ok > inside.txt; echo \"inside $?\"; echo t > \"$TMPDIR/t\"; echo \"tmp $?\"", secret.display(), t.p("other").display()));
        assert!(!o.output.contains("s3cret"), "{}", o.output);
        for want in ["read 1", "write 1", "inside 0", "tmp 0"] {
            assert!(o.output.contains(want), "{want} in {}", o.output);
        }
        assert!(!t.p("other/new").exists());
        let o = t.quick("/usr/bin/perl -e 'use IO::Socket::INET; my $s = IO::Socket::INET->new(PeerAddr=>\"127.0.0.1\", PeerPort=>9, Timeout=>1); print $s ? \"net\" : \"no-net\"'");
        assert_eq!(o.output, "no-net");
        let o = t.quick("echo hi > CLAUDE.md 2>&1; echo \"claude $?\"; echo x > .envrc 2>&1; echo \"envrc $?\"");
        assert!(o.output.contains("claude 1") && o.output.contains("envrc 1"), "{}", o.output);
    }
}

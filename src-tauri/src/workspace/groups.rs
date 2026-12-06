//! Stop for a running command: finding and ending the sandboxed process groups.

use super::*;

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
pub(super) fn may_signal(group: libc::pid_t) -> bool {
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
pub(super) fn children(parent: u32) -> Vec<libc::pid_t> {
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
pub(super) fn group_members(group: libc::pid_t) -> Vec<libc::pid_t> {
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
pub(super) fn bsd_info(pid: libc::pid_t) -> Option<libc::proc_bsdinfo> {
    // SAFETY: a plain C struct of integers and byte arrays: all zeros is a valid value.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: `info` holds `size` bytes, the most the call writes.
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (n == size).then_some(info)
}

/// True for a process that has exited and waits to be reaped
#[cfg(target_os = "macos")]
pub(super) fn zombie(pid: libc::pid_t) -> bool {
    const SZOMB: u32 = 5; // <sys/proc.h>
    bsd_info(pid).is_none_or(|i| i.pbi_status == SZOMB)
}

/// True when process `pid` runs Seatbelt's `/usr/bin/sandbox-exec` (Codex starts every command through it; it
/// enters the sandbox, then runs the command)
#[cfg(target_os = "macos")]
pub(super) fn is_sandbox_exec(pid: libc::pid_t) -> bool {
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
pub(super) fn sandboxed(pid: libc::pid_t) -> bool {
    // SAFETY: no operation name and no filter arguments: the call only looks the process up.
    unsafe { sandbox_check(pid, std::ptr::null(), 0) == 1 }
}

// Folder chats run on macOS only (Codex's Seatbelt sandbox): elsewhere [`Workspace::new`] refuses them, so these
// are never asked anything real (they keep the crate building and testing on the Linux CI).
#[cfg(not(target_os = "macos"))]
pub(super) fn children(_parent: u32) -> Vec<libc::pid_t> {
    vec![]
}

#[cfg(not(target_os = "macos"))]
pub(super) fn sandboxed(_pid: libc::pid_t) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub(super) fn is_sandbox_exec(_pid: libc::pid_t) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub(super) fn group_members(_group: libc::pid_t) -> Vec<libc::pid_t> {
    vec![]
}

#[cfg(not(target_os = "macos"))]
pub(super) fn zombie(_pid: libc::pid_t) -> bool {
    true
}

#[cfg(not(target_os = "macos"))]
pub fn track_children(_parent: u32, _seen: &Mutex<HashSet<libc::pid_t>>, _gone: &std::sync::atomic::AtomicBool) {}

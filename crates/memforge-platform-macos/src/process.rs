//! Process enumeration and metadata.

use std::ffi::CStr;
use std::fs::File;
use std::io::{self, Read};
use std::ptr;

use libc::{c_char, c_int, pid_t};
use memforge_core::{Error, ProcessArchitecture, ProcessId, ProcessInfo, Result};

pub(crate) fn pids() -> Result<Vec<pid_t>> {
    let failed = || Error::os("list processes", io::Error::last_os_error());
    // SAFETY: a null buffer only asks for the number of processes.
    let count = unsafe { libc::proc_listallpids(ptr::null_mut(), 0) };
    // Leave room for processes started in the meantime.
    let capacity = usize::try_from(count).map_err(|_| failed())? + 64;
    let mut pids: Vec<pid_t> = vec![0; capacity];
    let size = (capacity * size_of::<pid_t>()) as c_int;
    // SAFETY: `pids` is writable for `size` bytes.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
    pids.truncate(usize::try_from(count).map_err(|_| failed())?);
    pids.sort_unstable();
    Ok(pids)
}

pub(crate) fn find(pid: ProcessId) -> Result<ProcessInfo> {
    pid_t::try_from(pid.get())
        .ok()
        .and_then(info)
        .ok_or(Error::ProcessNotFound(pid))
}

/// Collects what is available, or `None` if there is no such process.
pub(crate) fn info(raw: pid_t) -> Option<ProcessInfo> {
    let pid = ProcessId::new(u32::try_from(raw).ok()?);
    let path = path(raw);
    // Only available for the user's own processes unless running as root.
    let details = details(raw);
    if details.is_none() && path.is_none() && !exists(raw) {
        return None;
    }
    let name = path
        .as_deref()
        .and_then(|path| path.rsplit('/').next())
        .map(str::to_owned)
        .or_else(|| name(raw))
        .unwrap_or_default();
    Some(ProcessInfo {
        parent_pid: details.as_ref().map(|info| ProcessId::new(info.pbi_ppid)),
        architecture: path.as_deref().and_then(architecture),
        owner: details.as_ref().map(|info| user_name(info.pbi_ruid)),
        start_time: details.as_ref().map(start_time),
        path,
        ..ProcessInfo::new(pid, name)
    })
}

fn details(pid: pid_t) -> Option<libc::proc_bsdinfo> {
    // SAFETY: the structure holds only integers, for which zero is valid.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_bsdinfo>() as c_int;
    // SAFETY: `info` is writable for `size` bytes.
    let written =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (written == size).then_some(info)
}

/// Microseconds since the Unix epoch.
fn start_time(info: &libc::proc_bsdinfo) -> u64 {
    info.pbi_start_tvsec
        .saturating_mul(1_000_000)
        .saturating_add(info.pbi_start_tvusec)
}

pub(crate) fn current_start_time(pid: ProcessId) -> Option<u64> {
    let raw = pid_t::try_from(pid.get()).ok()?;
    details(raw).as_ref().map(start_time)
}

fn exists(pid: pid_t) -> bool {
    // SAFETY: signal 0 only checks whether the process exists.
    let found = unsafe { libc::kill(pid, 0) } == 0;
    found || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn path(pid: pid_t) -> Option<String> {
    let mut buffer = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `buffer` is writable for its length.
    let len = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    text(&buffer, len)
}

fn name(pid: pid_t) -> Option<String> {
    let mut buffer = [0u8; 256];
    // SAFETY: `buffer` is writable for its length.
    let len = unsafe { libc::proc_name(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    text(&buffer, len)
}

/// Decodes a result of `libproc`, where a length of zero or less is a failure.
pub(crate) fn text(buffer: &[u8], len: c_int) -> Option<String> {
    let len = usize::try_from(len).ok().filter(|len| *len > 0)?;
    Some(String::from_utf8_lossy(buffer.get(..len)?).into_owned())
}

fn user_name(uid: libc::uid_t) -> String {
    let mut buffer = [0 as c_char; 4096];
    // SAFETY: the structure holds integers and pointers, for which zero is
    // valid.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found = ptr::null_mut();
    // SAFETY: all pointers are writable, and `buffer` for its length.
    let status = unsafe {
        libc::getpwuid_r(
            uid,
            &mut entry,
            buffer.as_mut_ptr(),
            buffer.len(),
            &mut found,
        )
    };
    if status != 0 || found.is_null() || entry.pw_name.is_null() {
        return uid.to_string();
    }
    // SAFETY: the call succeeded, so the name is NUL-terminated text in
    // `buffer`, which is still alive.
    unsafe { CStr::from_ptr(entry.pw_name) }
        .to_string_lossy()
        .into_owned()
}

/// Reads the architecture from the program file. A universal binary holds
/// several, and which one is running is not known, so the result is `None`.
fn architecture(path: &str) -> Option<ProcessArchitecture> {
    let mut header = [0; 8];
    File::open(path).ok()?.read_exact(&mut header).ok()?;
    let (magic, cpu) = header.split_at(4);
    let magic = u32::from_le_bytes(magic.try_into().ok()?);
    let cpu = u32::from_le_bytes(cpu.try_into().ok()?);
    match (magic, cpu) {
        (0xfeed_facf, 0x0100_0007) => Some(ProcessArchitecture::X86_64),
        (0xfeed_facf, 0x0100_000c) => Some(ProcessArchitecture::Arm64),
        _ => None,
    }
}

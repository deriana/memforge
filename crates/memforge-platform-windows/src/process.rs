//! Process enumeration and metadata.

use std::collections::HashMap;
use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use memforge_core::{Error, ProcessArchitecture, ProcessId, ProcessInfo, Result};
use windows_sys::Win32::Foundation::{FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::{
    GetLengthSid, GetTokenInformation, LookupAccountSidW, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::SystemInformation::{
    IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64,
    IMAGE_FILE_MACHINE_ARMNT, IMAGE_FILE_MACHINE_I386, IMAGE_FILE_MACHINE_UNKNOWN,
};
use windows_sys::Win32::System::Threading::{
    GetProcessInformation, GetProcessTimes, IsWow64Process2, OpenProcess, OpenProcessToken,
    PROCESS_ACCESS_RIGHTS, PROCESS_MACHINE_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    ProcessMachineTypeInfo, QueryFullProcessImageNameW,
};

/// Lists processes with only the fields that need no access to them.
pub(crate) fn entries() -> Result<Vec<ProcessInfo>> {
    let failed = |source| Error::os("list processes", source);
    // SAFETY: the call takes no pointers.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(failed(io::Error::last_os_error()));
    }
    // SAFETY: the snapshot handle is valid and nothing else owns it.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };

    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        // SAFETY: the structure holds only integers, for which zero is valid.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: the handle is open and `entry` is writable with its size set.
    if unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) } == 0 {
        return Err(failed(io::Error::last_os_error()));
    }
    let mut processes = Vec::new();
    loop {
        processes.push(ProcessInfo {
            parent_pid: Some(ProcessId::new(entry.th32ParentProcessID)),
            ..ProcessInfo::new(
                ProcessId::new(entry.th32ProcessID),
                from_wide(&entry.szExeFile),
            )
        });
        // SAFETY: as for the first call.
        if unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) } == 0 {
            return Ok(processes);
        }
    }
}

pub(crate) fn entry(pid: ProcessId) -> Result<Option<ProcessInfo>> {
    Ok(entries()?.into_iter().find(|process| process.pid == pid))
}

pub(crate) fn open(pid: ProcessId, access: PROCESS_ACCESS_RIGHTS) -> io::Result<OwnedHandle> {
    // SAFETY: the call takes no pointers.
    let handle = unsafe { OpenProcess(access, 0, pid.get()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle is valid and nothing else owns it.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// Looks up details that need a process handle.
#[derive(Default)]
pub(crate) struct Details {
    /// Account names by SID. Resolving one can involve a domain controller.
    accounts: HashMap<Vec<u8>, Option<String>>,
}

impl Details {
    /// Fills in what the OS reveals and leaves the rest empty.
    pub fn complete(&mut self, process: ProcessInfo) -> ProcessInfo {
        match open(process.pid, PROCESS_QUERY_LIMITED_INFORMATION) {
            Ok(handle) => self.complete_from(process, &handle),
            Err(error) => {
                tracing::debug!(pid = process.pid.get(), %error, "process details unavailable");
                process
            }
        }
    }

    pub fn complete_from(&mut self, process: ProcessInfo, handle: &OwnedHandle) -> ProcessInfo {
        ProcessInfo {
            path: image_path(handle),
            architecture: architecture(handle),
            owner: self.owner(handle),
            start_time: start_time(handle),
            ..process
        }
    }

    fn owner(&mut self, process: &OwnedHandle) -> Option<String> {
        let mut token = ptr::null_mut();
        // SAFETY: the handle is open and `token` is writable.
        if unsafe { OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut token) } == 0 {
            return None;
        }
        // SAFETY: the token handle is valid and nothing else owns it.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };

        let mut len = 0;
        // SAFETY: a null buffer of size zero only asks for the required size.
        unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                ptr::null_mut(),
                0,
                &mut len,
            )
        };
        if (len as usize) < size_of::<TOKEN_USER>() {
            return None;
        }
        // Elements of eight bytes give the alignment that TOKEN_USER needs.
        let mut buffer = vec![0u64; (len as usize).div_ceil(8)];
        // SAFETY: `buffer` is writable for at least `len` bytes.
        let filled = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                buffer.as_mut_ptr().cast(),
                len,
                &mut len,
            )
        };
        if filled == 0 {
            return None;
        }
        // SAFETY: the call succeeded, so the buffer starts with an initialised
        // TOKEN_USER, for which it is large enough and aligned.
        let sid = unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        // SAFETY: the SID was written by the OS and lies within `buffer`, which
        // is still alive, so its reported length is readable.
        let key = unsafe {
            std::slice::from_raw_parts(sid.cast::<u8>(), GetLengthSid(sid) as usize).to_vec()
        };
        self.accounts
            .entry(key)
            .or_insert_with(|| account_name(sid))
            .clone()
    }
}

/// `sid` has to point to a valid SID.
fn account_name(sid: *mut c_void) -> Option<String> {
    let mut name = [0u16; 257];
    let mut domain = [0u16; 257];
    let (mut name_len, mut domain_len) = (name.len() as u32, domain.len() as u32);
    let mut kind = 0;
    // SAFETY: the SID is valid and the buffers are writable for the given
    // number of characters.
    let found = unsafe {
        LookupAccountSidW(
            ptr::null(),
            sid,
            name.as_mut_ptr(),
            &mut name_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        )
    };
    (found != 0).then(|| match (from_wide(&domain), from_wide(&name)) {
        (domain, name) if domain.is_empty() => name,
        (domain, name) => format!("{domain}\\{name}"),
    })
}

fn image_path(process: &OwnedHandle) -> Option<String> {
    let mut buffer = vec![0u16; 32_768];
    let mut len = buffer.len() as u32;
    // SAFETY: the handle is open and `buffer` is writable for `len` characters.
    let found = unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, buffer.as_mut_ptr(), &mut len)
    };
    (found != 0).then(|| from_wide(&buffer))
}

/// Creation time in units of 100 ns since 1601.
fn start_time(process: &OwnedHandle) -> Option<u64> {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: the handle is open and all four structures are writable.
    let found = unsafe {
        GetProcessTimes(
            process.as_raw_handle(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    (found != 0).then(|| u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

fn architecture(process: &OwnedHandle) -> Option<ProcessArchitecture> {
    // Windows 11 names the architecture directly.
    // SAFETY: the structure holds only integers, for which zero is valid.
    let mut info: PROCESS_MACHINE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open and `info` is writable with the given size.
    let known = unsafe {
        GetProcessInformation(
            process.as_raw_handle(),
            ProcessMachineTypeInfo,
            (&raw mut info).cast(),
            size_of::<PROCESS_MACHINE_INFORMATION>() as u32,
        )
    };
    if known != 0 {
        return from_machine(info.ProcessMachine);
    }

    let (mut guest, mut native) = (0, 0);
    // SAFETY: the handle is open and both integers are writable.
    if unsafe { IsWow64Process2(process.as_raw_handle(), &mut guest, &mut native) } == 0 {
        return None;
    }
    match (guest, native) {
        // Emulated x86_64 processes look native here, so there is no telling.
        (IMAGE_FILE_MACHINE_UNKNOWN, IMAGE_FILE_MACHINE_ARM64) => None,
        (IMAGE_FILE_MACHINE_UNKNOWN, native) => from_machine(native),
        (guest, _) => from_machine(guest),
    }
}

fn from_machine(machine: IMAGE_FILE_MACHINE) -> Option<ProcessArchitecture> {
    match machine {
        IMAGE_FILE_MACHINE_I386 => Some(ProcessArchitecture::X86),
        IMAGE_FILE_MACHINE_AMD64 => Some(ProcessArchitecture::X86_64),
        IMAGE_FILE_MACHINE_ARMNT => Some(ProcessArchitecture::Arm),
        IMAGE_FILE_MACHINE_ARM64 => Some(ProcessArchitecture::Arm64),
        _ => None,
    }
}

/// Decodes text up to the first NUL.
pub(crate) fn from_wide(text: &[u16]) -> String {
    let len = text
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(text.len());
    String::from_utf16_lossy(&text[..len])
}

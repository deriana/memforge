//! Region listing, memory reads, writes and protection.

use std::io;
use std::os::windows::io::{AsRawHandle, OwnedHandle};

use memforge_core::backend::read_by_page;
use memforge_core::{
    AddressRange, Error, MemoryAddress, MemoryPermissions, MemoryRegion, MemoryState, MemoryType,
    ProcessId, ProcessInfo, ProcessMemory, ProtectableMemory, Result, WritableMemory,
};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{GetLogicalDrives, QueryDosDeviceW};
use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE, MEMORY_BASIC_INFORMATION,
    PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD,
    PAGE_NOACCESS, PAGE_NOCACHE, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOMBINE, PAGE_WRITECOPY,
    VirtualProtectEx, VirtualQueryEx,
};
use windows_sys::Win32::System::ProcessStatus::K32GetMappedFileNameW;
use windows_sys::Win32::System::Threading::{
    PROCESS_QUERY_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_VM_OPERATION, PROCESS_VM_READ,
    PROCESS_VM_WRITE, WaitForSingleObject,
};

use crate::process::{self, Details, from_wide};

/// Page size of every architecture Windows 10 and 11 run on.
const PAGE_SIZE: usize = 4096;

/// What a process is opened for, apart from looking at it.
#[derive(Clone, Copy)]
pub(crate) enum Access {
    Read,
    Write,
    Protect,
}

pub(crate) struct WindowsProcess {
    /// Keeps the pid from being reused, so it always means this process.
    handle: OwnedHandle,
    info: ProcessInfo,
}

impl WindowsProcess {
    pub fn open(pid: ProcessId, purpose: Access) -> Result<Self> {
        // Exactly what listing regions, reading and noticing an exit require.
        let access = PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_SYNCHRONIZE;
        let access = match purpose {
            Access::Read => access,
            Access::Write => access | PROCESS_VM_WRITE | PROCESS_VM_OPERATION,
            Access::Protect => access | PROCESS_VM_OPERATION,
        };
        let handle = process::open(pid, access).map_err(|error| match os_code(&error) {
            Some(ERROR_ACCESS_DENIED) => denied(pid),
            // The idle process is listed but can never be opened.
            Some(ERROR_INVALID_PARAMETER) if pid.get() == 0 => denied(pid),
            Some(ERROR_INVALID_PARAMETER) => Error::ProcessNotFound(pid),
            _ => Error::os(format!("open process {pid}"), error),
        })?;
        // The handle pins the pid, so this entry describes the opened process.
        let entry = process::entry(pid)?.ok_or(Error::ProcessNotFound(pid))?;
        let info = Details::default().complete_from(entry, &handle);
        let process = Self { handle, info };
        // Windows can still open and list a process shortly after its end.
        if process.has_exited() {
            return Err(Error::ProcessNotFound(pid));
        }
        tracing::debug!(pid = pid.get(), "attached");
        Ok(process)
    }

    fn has_exited(&self) -> bool {
        // SAFETY: the handle is open and allows synchronisation.
        unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) == WAIT_OBJECT_0 }
    }

    fn query(&self, address: usize) -> io::Result<MEMORY_BASIC_INFORMATION> {
        // SAFETY: the structure holds only integers and pointers, for which
        // zero is valid.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the handle is open and `info` is writable with the given
        // size. The address is only looked up in the target.
        let written = unsafe {
            VirtualQueryEx(
                self.handle.as_raw_handle(),
                address as *const _,
                &mut info,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if written == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(info)
    }

    fn mapped_file(&self, address: usize, drives: &[(String, String)]) -> Option<String> {
        let mut buffer = [0u16; 1024];
        // SAFETY: the handle is open and `buffer` is writable for its length.
        let len = unsafe {
            K32GetMappedFileNameW(
                self.handle.as_raw_handle(),
                address as *const _,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        };
        (len != 0).then(|| to_drive_path(&from_wide(&buffer), drives))
    }

    fn read_all(&self, address: MemoryAddress, buffer: &mut [u8]) -> bool {
        let Ok(address) = usize::try_from(address.get()) else {
            return false;
        };
        let mut read = 0;
        // SAFETY: the handle is open and `buffer` is writable for its length.
        // The address is only used in the target, where the OS validates it.
        let succeeded = unsafe {
            ReadProcessMemory(
                self.handle.as_raw_handle(),
                address as *const _,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &mut read,
            )
        };
        succeeded != 0 && read == buffer.len()
    }

    /// How many bytes from `address` on, up to `len`, the process may write.
    fn writable_len(&self, address: usize, len: usize) -> usize {
        let mut done = 0;
        while done < len {
            let Some(current) = address.checked_add(done) else {
                break;
            };
            let Ok(info) = self.query(current) else {
                break;
            };
            let writable = info.State == MEM_COMMIT
                && info.Protect & PAGE_GUARD == 0
                && permissions(info.Protect).write;
            // The query rounds down to a page, so this is never negative.
            let skipped = current - info.BaseAddress as usize;
            if !writable || info.RegionSize <= skipped {
                break;
            }
            done = len.min(done + (info.RegionSize - skipped));
        }
        done
    }
}

impl ProcessMemory for WindowsProcess {
    fn process(&self) -> &ProcessInfo {
        &self.info
    }

    fn regions(&self) -> Result<Vec<MemoryRegion>> {
        if self.has_exited() {
            return Err(Error::ProcessExited(self.info.pid));
        }
        let drives = drives();
        let mut regions = Vec::new();
        let mut address = 0usize;
        loop {
            let info = match self.query(address) {
                Ok(info) => info,
                // The address lies past the end of user space.
                Err(error) if os_code(&error) == Some(ERROR_INVALID_PARAMETER) => break,
                Err(_) if self.has_exited() => {
                    return Err(Error::ProcessExited(self.info.pid));
                }
                Err(error) => {
                    return Err(Error::os(
                        format!("list memory of {}", self.info.pid),
                        error,
                    ));
                }
            };
            if info.State != MEM_FREE {
                let base = info.BaseAddress as usize;
                let range =
                    AddressRange::new(MemoryAddress::new(base as u64), info.RegionSize as u64)?;
                let backing = matches!(info.Type, MEM_IMAGE | MEM_MAPPED)
                    .then(|| self.mapped_file(base, &drives))
                    .flatten();
                regions.push(MemoryRegion {
                    state: if info.State == MEM_COMMIT {
                        MemoryState::Committed
                    } else {
                        MemoryState::Reserved
                    },
                    memory_type: match info.Type {
                        MEM_PRIVATE => MemoryType::Anonymous,
                        MEM_MAPPED => MemoryType::Mapped,
                        MEM_IMAGE => MemoryType::Image,
                        _ => MemoryType::Unknown,
                    },
                    // Reserved memory has no protection yet.
                    initial_permissions: (info.State == MEM_COMMIT)
                        .then(|| permissions(info.AllocationProtect)),
                    copy_on_write: Some(is_copy_on_write(info.Protect)),
                    shared: sharing(info.Type, info.AllocationProtect),
                    guarded: info.Protect & PAGE_GUARD != 0,
                    backing,
                    ..MemoryRegion::new(range, permissions(info.Protect))
                });
            }
            match (info.BaseAddress as usize).checked_add(info.RegionSize) {
                Some(next) if next > address => address = next,
                _ => break,
            }
        }
        Ok(regions)
    }

    fn read(&self, address: MemoryAddress, buffer: &mut [u8]) -> Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        if self.read_all(address, buffer) {
            return Ok(buffer.len());
        }
        // One inaccessible page makes the call fail for the whole range.
        let count = read_by_page(address, buffer, PAGE_SIZE, |address, page| {
            self.read_all(address, page)
        });
        if count > 0 {
            Ok(count)
        } else if self.has_exited() {
            Err(Error::ProcessExited(self.info.pid))
        } else {
            let range = AddressRange::new(address, buffer.len() as u64)?;
            Err(Error::Unreadable(range))
        }
    }
}

impl WritableMemory for WindowsProcess {
    fn write(&self, address: MemoryAddress, data: &[u8]) -> Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        let mut written = 0;
        if let Ok(target) = usize::try_from(address.get()) {
            // `WriteProcessMemory` makes read-only pages writable by itself. To
            // leave the protection alone, only offer it writable ones.
            let len = self.writable_len(target, data.len());
            if len > 0 {
                // SAFETY: the handle is open and `data` holds at least `len`
                // bytes. The address is only used in the target, where the OS
                // validates it.
                unsafe {
                    WriteProcessMemory(
                        self.handle.as_raw_handle(),
                        target as *const _,
                        data.as_ptr().cast(),
                        len,
                        &mut written,
                    )
                };
            }
        }
        if written > 0 {
            Ok(written)
        } else if self.has_exited() {
            Err(Error::ProcessExited(self.info.pid))
        } else {
            Err(Error::Unwritable {
                range: AddressRange::new(address, data.len() as u64)?,
                reason: "it is not mapped, or its protection does not allow writing".into(),
            })
        }
    }
}

impl ProtectableMemory for WindowsProcess {
    fn page_size(&self) -> u64 {
        PAGE_SIZE as u64
    }

    fn protect(&self, range: AddressRange, permissions: MemoryPermissions) -> Result<()> {
        let refused = |reason: String| Error::ProtectionUnchanged { range, reason };
        let (Ok(start), Ok(size)) = (
            usize::try_from(range.start().get()),
            usize::try_from(range.size()),
        ) else {
            return Err(refused("it is not mapped".into()));
        };
        let failed = |error: &io::Error| {
            if self.has_exited() {
                Error::ProcessExited(self.info.pid)
            } else {
                refused(format!("Windows does not allow it: {error}"))
            }
        };
        let info = self.query(start).map_err(|error| failed(&error))?;
        if info.Protect & PAGE_GUARD != 0 {
            return Err(refused("it is a guard page".into()));
        }
        let protect = protection(permissions, info.Protect, info.AllocationProtect);
        let mut previous = 0;
        // SAFETY: the handle is open and `previous` is writable. The address is
        // only used in the target, where the OS validates it.
        let succeeded = unsafe {
            VirtualProtectEx(
                self.handle.as_raw_handle(),
                start as *const _,
                size,
                protect,
                &mut previous,
            )
        };
        if succeeded == 0 {
            return Err(failed(&io::Error::last_os_error()));
        }
        Ok(())
    }
}

fn denied(pid: ProcessId) -> Error {
    Error::PermissionDenied {
        operation: format!("open process {pid}"),
        hint: "it belongs to another user or is protected by Windows; \
               running MemForge as administrator may help"
            .into(),
    }
}

fn os_code(error: &io::Error) -> Option<u32> {
    error.raw_os_error().map(i32::cast_unsigned)
}

fn permissions(protect: u32) -> MemoryPermissions {
    // The upper bits are modifiers such as PAGE_GUARD.
    match protect & 0xff {
        PAGE_READONLY => MemoryPermissions::READ,
        PAGE_READWRITE | PAGE_WRITECOPY => MemoryPermissions::READ_WRITE,
        PAGE_EXECUTE => MemoryPermissions::new(false, false, true),
        PAGE_EXECUTE_READ => MemoryPermissions::READ_EXECUTE,
        PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY => MemoryPermissions::new(true, true, true),
        _ => MemoryPermissions::NONE,
    }
}

fn is_copy_on_write(protect: u32) -> bool {
    matches!(protect & 0xff, PAGE_WRITECOPY | PAGE_EXECUTE_WRITECOPY)
}

/// The flags for `permissions` in a region with these current and initial ones.
fn protection(permissions: MemoryPermissions, current: u32, initial: u32) -> u32 {
    let MemoryPermissions {
        read,
        write,
        execute,
    } = permissions;
    // Plain write access to a private view of a file would be refused.
    let copy = is_copy_on_write(initial);
    let flags = match (read, write, execute) {
        (_, true, true) if copy => PAGE_EXECUTE_WRITECOPY,
        (_, true, true) => PAGE_EXECUTE_READWRITE,
        (_, true, false) if copy => PAGE_WRITECOPY,
        (_, true, false) => PAGE_READWRITE,
        (true, false, true) => PAGE_EXECUTE_READ,
        (false, false, true) => PAGE_EXECUTE,
        (true, false, false) => PAGE_READONLY,
        // Cannot be combined with other flags.
        (false, false, false) => return PAGE_NOACCESS,
    };
    flags | current & (PAGE_NOCACHE | PAGE_WRITECOMBINE)
}

/// `allocation_protect` still shows a copy-on-write view after a page was
/// written and its current protection became plain read-write.
fn sharing(memory_type: u32, allocation_protect: u32) -> Option<bool> {
    match memory_type {
        MEM_PRIVATE => Some(false),
        MEM_MAPPED => Some(!is_copy_on_write(allocation_protect)),
        // Images can mix copy-on-write and shared sections.
        _ => None,
    }
}

/// Device names and the drive letters assigned to them.
fn drives() -> Vec<(String, String)> {
    // SAFETY: the call takes no arguments.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|index| mask & (1 << index) != 0)
        .filter_map(|index| {
            let letter = format!("{}:", char::from(b'A' + index));
            let name: Vec<u16> = letter.encode_utf16().chain([0]).collect();
            let mut buffer = [0u16; 1024];
            // SAFETY: `name` ends with NUL and `buffer` is writable for its
            // length.
            let len =
                unsafe { QueryDosDeviceW(name.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) };
            (len != 0).then(|| (from_wide(&buffer), letter))
        })
        .collect()
}

/// Turns `\Device\HarddiskVolume3\file` into `C:\file` where possible.
fn to_drive_path(path: &str, drives: &[(String, String)]) -> String {
    drives
        .iter()
        .find_map(|(device, letter)| {
            let rest = path.strip_prefix(device.as_str())?;
            rest.starts_with('\\').then(|| format!("{letter}{rest}"))
        })
        .unwrap_or_else(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protection_flags_are_translated() {
        assert_eq!(permissions(PAGE_READWRITE | PAGE_GUARD).to_string(), "rw-");
        assert_eq!(permissions(PAGE_EXECUTE).to_string(), "--x");
        assert_eq!(permissions(PAGE_EXECUTE_WRITECOPY).to_string(), "rwx");
        assert_eq!(permissions(0), MemoryPermissions::NONE);
    }

    #[test]
    fn permissions_become_protection_flags() {
        for text in ["---", "r--", "rw-", "r-x", "rwx", "--x"] {
            let wanted: MemoryPermissions = text.parse().unwrap();
            for initial in [PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE_WRITECOPY] {
                let flags = protection(wanted, PAGE_READONLY, initial);
                assert_eq!(permissions(flags), wanted);
                let copies = wanted.write && initial != PAGE_READWRITE;
                assert_eq!(is_copy_on_write(flags), copies);
            }
        }
        let flags = protection(
            MemoryPermissions::READ,
            PAGE_READWRITE | PAGE_NOCACHE,
            PAGE_READWRITE,
        );
        assert_eq!(flags, PAGE_READONLY | PAGE_NOCACHE);
    }

    #[test]
    fn copy_on_write_views_are_private() {
        assert_eq!(sharing(MEM_PRIVATE, PAGE_READWRITE), Some(false));
        assert_eq!(sharing(MEM_MAPPED, PAGE_READWRITE), Some(true));
        assert_eq!(sharing(MEM_MAPPED, PAGE_WRITECOPY), Some(false));
        assert_eq!(sharing(MEM_IMAGE, PAGE_EXECUTE_WRITECOPY), None);
    }

    #[test]
    fn device_paths_use_the_matching_drive() {
        let drives = [
            (r"\Device\HarddiskVolume1".to_owned(), "D:".to_owned()),
            (r"\Device\HarddiskVolume12".to_owned(), "C:".to_owned()),
        ];
        let convert = |path| to_drive_path(path, &drives);
        assert_eq!(convert(r"\Device\HarddiskVolume12\a\b.dll"), r"C:\a\b.dll");
        assert_eq!(
            convert(r"\Device\Mup\server\b.dll"),
            r"\Device\Mup\server\b.dll"
        );
    }
}

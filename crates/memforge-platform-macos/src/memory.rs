//! Region listing, memory reads, writes and protection.

use std::io;

use libc::pid_t;
use mach2::kern_return::{KERN_INVALID_ADDRESS, KERN_SUCCESS, kern_return_t};
use mach2::mach_port::mach_port_deallocate;
use mach2::port::{MACH_PORT_NULL, mach_port_t};
use mach2::traps::{mach_task_self, task_for_pid};
use mach2::vm::{mach_vm_protect, mach_vm_read_overwrite, mach_vm_region, mach_vm_write};
use mach2::vm_prot::{VM_PROT_EXECUTE, VM_PROT_NONE, VM_PROT_READ, VM_PROT_WRITE};
use mach2::vm_region::{
    SM_EMPTY, VM_REGION_BASIC_INFO_64, VM_REGION_EXTENDED_INFO, vm_region_basic_info_64,
    vm_region_extended_info,
};
use memforge_core::backend::{mark_images, read_by_page};
use memforge_core::{
    AddressRange, Error, MemoryAddress, MemoryPermissions, MemoryRegion, MemoryState, MemoryType,
    ProcessId, ProcessInfo, ProcessMemory, ProtectableMemory, Result, WritableMemory,
};

use crate::process;

/// Regions of this size or more are checked for storage. Smaller ones are not
/// worth another call.
const LARGE_REGION: u64 = 16 << 20;

/// A send right to a task port, released when dropped.
struct TaskPort(mach_port_t);

impl Drop for TaskPort {
    fn drop(&mut self) {
        // SAFETY: this value owns the send right and gives it up only here.
        unsafe { mach_port_deallocate(mach_task_self(), self.0) };
    }
}

pub(crate) struct MacProcess {
    /// Refers to this process even if its pid is reused.
    task: TaskPort,
    raw_pid: pid_t,
    info: ProcessInfo,
    page_size: usize,
}

impl MacProcess {
    pub fn open(pid: ProcessId) -> Result<Self> {
        let info = process::find(pid)?;
        let raw_pid = pid_t::try_from(pid.get()).map_err(|_| Error::ProcessNotFound(pid))?;
        let mut port = MACH_PORT_NULL;
        // SAFETY: `port` is writable.
        let status = unsafe { task_for_pid(mach_task_self(), raw_pid, &mut port) };
        if status != KERN_SUCCESS || port == MACH_PORT_NULL {
            // The call reports every refusal as the same general failure.
            return Err(match process::find(pid) {
                Ok(_) => Error::PermissionDenied {
                    operation: format!("get the task port of process {pid}"),
                    hint: "macOS requires root or a debugger entitlement, and never allows it \
                           for processes under System Integrity Protection"
                        .into(),
                },
                Err(error) => error,
            });
        }
        let task = TaskPort(port);
        // The pid may have changed hands before the port was obtained.
        if process::current_start_time(pid) != info.start_time {
            return Err(Error::ProcessNotFound(pid));
        }
        // SAFETY: the call takes no pointers.
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        tracing::debug!(pid = pid.get(), "attached");
        Ok(Self {
            task,
            raw_pid,
            info,
            page_size: usize::try_from(page_size).unwrap_or(4096).max(1),
        })
    }

    fn has_exited(&self) -> bool {
        let current = process::current_start_time(self.info.pid);
        current.is_none() || current != self.info.start_time
    }

    fn mapped_file(&self, address: u64) -> Option<String> {
        let mut buffer = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: `buffer` is writable for its length.
        let len = unsafe {
            libc::proc_regionfilename(
                self.raw_pid,
                address,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
            )
        };
        process::text(&buffer, len)
    }

    /// Whether a private region without a file has never been used. Allocators set
    /// aside many gigabytes that way, which would take minutes to search.
    fn is_untouched(&self, range: AddressRange) -> bool {
        let (mut address, mut size) = (range.start().get(), 0);
        let mut info = vm_region_extended_info::default();
        let mut count = vm_region_extended_info::count();
        let mut object = MACH_PORT_NULL;
        // SAFETY: all pointers are writable, and `count` states the size of
        // `info` in the unit that the call expects.
        let status = unsafe {
            mach_vm_region(
                self.task.0,
                &mut address,
                &mut size,
                VM_REGION_EXTENDED_INFO,
                (&raw mut info).cast(),
                &mut count,
                &mut object,
            )
        };
        // The memory may have changed since the region was listed.
        if status != KERN_SUCCESS || address != range.start().get() || size != range.size() {
            return false;
        }
        let used = u64::from(info.pages_resident) + u64::from(info.pages_swapped_out);
        info.external_pager == 0 && (info.share_mode == SM_EMPTY || used == 0)
    }

    fn read_all(&self, address: MemoryAddress, buffer: &mut [u8]) -> bool {
        let mut read = 0;
        // SAFETY: `buffer` is writable for its length. The address is only
        // used in the target, where the kernel validates it.
        let status = unsafe {
            mach_vm_read_overwrite(
                self.task.0,
                address.get(),
                buffer.len() as u64,
                buffer.as_mut_ptr() as u64,
                &mut read,
            )
        };
        status == KERN_SUCCESS && read == buffer.len() as u64
    }
}

impl ProcessMemory for MacProcess {
    fn process(&self) -> &ProcessInfo {
        &self.info
    }

    fn regions(&self) -> Result<Vec<MemoryRegion>> {
        let mut regions = Vec::new();
        let mut address = 0;
        loop {
            let mut size = 0;
            // SAFETY: the structure holds only integers, for which zero is
            // valid.
            let mut info: vm_region_basic_info_64 = unsafe { std::mem::zeroed() };
            let mut count = vm_region_basic_info_64::count();
            let mut object = MACH_PORT_NULL;
            // SAFETY: all pointers are writable, and `count` states the size
            // of `info` in the unit that the call expects.
            let status = unsafe {
                mach_vm_region(
                    self.task.0,
                    &mut address,
                    &mut size,
                    VM_REGION_BASIC_INFO_64,
                    (&raw mut info).cast(),
                    &mut count,
                    &mut object,
                )
            };
            match status {
                KERN_SUCCESS => {}
                // There is no further region.
                KERN_INVALID_ADDRESS if !self.has_exited() => break,
                _ if self.has_exited() => return Err(Error::ProcessExited(self.info.pid)),
                _ => return Err(kernel_error(self.info.pid, status)),
            }
            // The structure is packed, so copy the fields before using them.
            let (protection, shared) = (info.protection, info.shared);
            let range = AddressRange::new(MemoryAddress::new(address), size)?;
            let backing = self.mapped_file(address);
            let shared = shared != 0;
            let is_reserved = backing.is_none()
                && !shared
                && range.size() >= LARGE_REGION
                && self.is_untouched(range);
            regions.push(MemoryRegion {
                state: if is_reserved {
                    MemoryState::Reserved
                } else {
                    MemoryState::Committed
                },
                memory_type: if backing.is_some() || shared {
                    MemoryType::Mapped
                } else {
                    MemoryType::Anonymous
                },
                shared: Some(shared),
                backing,
                ..MemoryRegion::new(
                    range,
                    MemoryPermissions::new(
                        protection & VM_PROT_READ != 0,
                        protection & VM_PROT_WRITE != 0,
                        protection & VM_PROT_EXECUTE != 0,
                    ),
                )
            });
            address = range.end().get();
        }
        mark_images(&mut regions);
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
        let count = read_by_page(address, buffer, self.page_size, |address, page| {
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

impl WritableMemory for MacProcess {
    fn write(&self, address: MemoryAddress, data: &[u8]) -> Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        let range = AddressRange::new(address, data.len() as u64)?;
        let len = u32::try_from(data.len())
            .map_err(|_| Error::InvalidInput("too many bytes for one write".into()))?;
        // SAFETY: `data` is readable for `len` bytes. The address is only used
        // in the target, where the kernel validates it and respects the
        // protection of each page.
        let status =
            unsafe { mach_vm_write(self.task.0, address.get(), data.as_ptr() as usize, len) };
        if status == KERN_SUCCESS {
            Ok(data.len())
        } else if self.has_exited() {
            Err(Error::ProcessExited(self.info.pid))
        } else {
            Err(Error::Unwritable {
                range,
                reason: format!(
                    "it is not mapped, or its protection does not allow writing \
                     (Mach error {status:#x})"
                ),
            })
        }
    }
}

impl ProtectableMemory for MacProcess {
    fn page_size(&self) -> u64 {
        self.page_size as u64
    }

    fn protect(&self, range: AddressRange, permissions: MemoryPermissions) -> Result<()> {
        let flag = |set, flag| if set { flag } else { VM_PROT_NONE };
        let protection = flag(permissions.read, VM_PROT_READ)
            | flag(permissions.write, VM_PROT_WRITE)
            | flag(permissions.execute, VM_PROT_EXECUTE);
        // SAFETY: the call takes no pointers. The address is only used in the
        // target, where the kernel validates it. The highest protection that
        // the memory may ever get stays as it is.
        let status = unsafe {
            mach_vm_protect(
                self.task.0,
                range.start().get(),
                range.size(),
                0,
                protection,
            )
        };
        if status == KERN_SUCCESS {
            Ok(())
        } else if self.has_exited() {
            Err(Error::ProcessExited(self.info.pid))
        } else {
            Err(Error::ProtectionUnchanged {
                range,
                reason: format!("macOS does not allow it (Mach error {status:#x})"),
            })
        }
    }
}

fn kernel_error(pid: ProcessId, status: kern_return_t) -> Error {
    Error::os(
        format!("list memory of process {pid}"),
        io::Error::other(format!("Mach error {status:#x}")),
    )
}

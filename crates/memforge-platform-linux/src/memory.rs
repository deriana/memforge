//! Region listing, memory reads and writes.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;

use memforge_core::backend::read_by_page;
use memforge_core::{
    AddressRange, Capability, Error, MemoryAddress, MemoryRegion, ProcessInfo, ProcessMemory,
    Result, WritableMemory,
};

use crate::parse::{self, Stat};
use crate::platform::{proc_file, read_condition, read_lossy};

pub(crate) struct LinuxProcess {
    info: ProcessInfo,
    /// Stays tied to this process. Once it exits, reading the file fails, even
    /// if the pid has been given to another process.
    stat: File,
    page_size: usize,
}

impl LinuxProcess {
    /// Checks that the process can be read before returning.
    pub fn open(info: ProcessInfo) -> Result<Self> {
        let stat = File::open(proc_file(info.pid, "stat"))
            .map_err(|_| Error::ProcessNotFound(info.pid))?;
        // SAFETY: the call takes no pointers.
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        let process = Self {
            stat,
            page_size: usize::try_from(page_size).unwrap_or(4096).max(1),
            info,
        };
        // The pid may have changed hands since `info` was collected.
        let start_time = process.current_stat().map(|stat| stat.start_time);
        if start_time.is_none() || start_time != process.info.start_time {
            return Err(Error::ProcessNotFound(process.info.pid));
        }

        let regions = process.regions()?;
        if regions.is_empty() {
            return Err(Error::Unsupported {
                capability: Capability::RegionInspection,
                platform: "Linux".into(),
                reason: format!("process {} is a kernel thread", process.info.identity()),
            });
        }
        // Listing regions needs less permission than reading them, so try the
        // latter as well. Whether these particular bytes exist is irrelevant.
        if let Some(region) = regions.iter().find(|region| region.is_readable()) {
            match process.read(region.range.start(), &mut [0]) {
                Ok(_) | Err(Error::Unreadable(_)) => {}
                Err(error) => return Err(error),
            }
        }
        tracing::debug!(pid = process.info.pid.get(), "attached");
        Ok(process)
    }

    fn current_stat(&self) -> Option<Stat> {
        let mut buffer = [0; 1024];
        let len = self.stat.read_at(&mut buffer, 0).ok()?;
        Stat::parse(&String::from_utf8_lossy(&buffer[..len]))
    }

    fn has_exited(&self) -> bool {
        self.current_stat().is_none_or(|stat| stat.has_exited())
    }

    fn raw_target(&self, address: MemoryAddress) -> io::Result<(libc::pid_t, usize)> {
        let invalid = || io::Error::from_raw_os_error(libc::EFAULT);
        Ok((
            self.info.pid.get().try_into().map_err(|_| invalid())?,
            address.get().try_into().map_err(|_| invalid())?,
        ))
    }

    fn read_some(&self, address: MemoryAddress, buffer: &mut [u8]) -> io::Result<usize> {
        let (pid, address) = self.raw_target(address)?;
        let local = libc::iovec {
            iov_base: buffer.as_mut_ptr().cast(),
            iov_len: buffer.len(),
        };
        let remote = libc::iovec {
            iov_base: address as *mut _,
            iov_len: buffer.len(),
        };
        // SAFETY: `local` describes `buffer`, which is writable. `remote` is
        // only used in the target, where the kernel validates it.
        let count = unsafe { libc::process_vm_readv(pid, &local, 1, &remote, 1, 0) };
        usize::try_from(count).map_err(|_| io::Error::last_os_error())
    }
}

impl ProcessMemory for LinuxProcess {
    fn process(&self) -> &ProcessInfo {
        &self.info
    }

    fn regions(&self) -> Result<Vec<MemoryRegion>> {
        let pid = self.info.pid;
        let maps = read_lossy(&proc_file(pid, "maps"));
        // Checked afterwards, so that the text is known to be from this process.
        if self.has_exited() {
            return Err(Error::ProcessExited(pid));
        }
        let maps = maps.map_err(|error| match error.raw_os_error() {
            Some(libc::EACCES | libc::EPERM) => Error::PermissionDenied {
                operation: format!("list memory of process {pid}"),
                hint: "it belongs to another user or does not allow inspection; \
                       running MemForge as root may help"
                    .into(),
            },
            _ => Error::os(format!("list memory of process {pid}"), error),
        })?;
        parse::regions(&maps).ok_or_else(|| {
            Error::os(
                format!("list memory of process {pid}"),
                io::Error::from(io::ErrorKind::InvalidData),
            )
        })
    }

    fn read(&self, address: MemoryAddress, buffer: &mut [u8]) -> Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let mut result = self.read_some(address, buffer);
        if matches!(&result, Err(error) if error.raw_os_error() == Some(libc::EFAULT)) {
            // A failure need not mean that the first page is inaccessible.
            let count = read_by_page(address, buffer, self.page_size, |address, page| {
                self.read_some(address, page)
                    .is_ok_and(|count| count == page.len())
            });
            if count > 0 {
                result = Ok(count);
            }
        }
        // Checked afterwards: if the process is alive now, the pid was still
        // its own during the read.
        if self.has_exited() {
            return Err(Error::ProcessExited(self.info.pid));
        }
        let error = match result {
            Ok(count) if count > 0 => return Ok(count),
            Ok(_) => None,
            Err(error) => Some(error),
        };
        let operation = format!("read memory of process {}", self.info.pid);
        match error.as_ref().and_then(io::Error::raw_os_error) {
            Some(libc::EPERM | libc::EACCES) => Err(Error::PermissionDenied {
                operation,
                hint: read_condition(),
            }),
            Some(libc::ENOSYS) => Err(Error::Unsupported {
                capability: Capability::MemoryReading,
                platform: "Linux".into(),
                reason: "the kernel or a sandbox does not provide process_vm_readv".into(),
            }),
            None | Some(libc::EFAULT) => Err(Error::Unreadable(AddressRange::new(
                address,
                buffer.len() as u64,
            )?)),
            Some(code) => Err(Error::os(operation, io::Error::from_raw_os_error(code))),
        }
    }
}

impl WritableMemory for LinuxProcess {
    fn write(&self, address: MemoryAddress, data: &[u8]) -> Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        // The pid could belong to another process by now. This leaves a tiny
        // gap, because Linux offers no such call for a pidfd.
        if self.has_exited() {
            return Err(Error::ProcessExited(self.info.pid));
        }
        let result = self.raw_target(address).and_then(|(pid, address)| {
            let local = libc::iovec {
                // The call does not write through this pointer.
                iov_base: data.as_ptr().cast_mut().cast(),
                iov_len: data.len(),
            };
            let remote = libc::iovec {
                iov_base: address as *mut _,
                iov_len: data.len(),
            };
            // SAFETY: `local` describes `data`, which is only read. `remote` is
            // only used in the target, where the kernel validates it and
            // respects the protection of each page.
            let count = unsafe { libc::process_vm_writev(pid, &local, 1, &remote, 1, 0) };
            usize::try_from(count).map_err(|_| io::Error::last_os_error())
        });
        let operation = format!("change memory of process {}", self.info.pid);
        let code = match result {
            Ok(count) if count > 0 => return Ok(count),
            Ok(_) => None,
            Err(error) => error.raw_os_error(),
        };
        match code {
            Some(libc::ESRCH) => Err(Error::ProcessExited(self.info.pid)),
            Some(libc::EPERM | libc::EACCES) => Err(Error::PermissionDenied {
                operation,
                hint: read_condition(),
            }),
            Some(libc::ENOSYS) => Err(Error::Unsupported {
                capability: Capability::MemoryWriting,
                platform: "Linux".into(),
                reason: "the kernel or a sandbox does not provide process_vm_writev".into(),
            }),
            None | Some(libc::EFAULT) => Err(Error::Unwritable {
                range: AddressRange::new(address, data.len() as u64)?,
                reason: "it is not mapped, or its protection does not allow writing".into(),
            }),
            Some(code) => Err(Error::os(operation, io::Error::from_raw_os_error(code))),
        }
    }
}

//! Process enumeration, metadata and capabilities.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use memforge_core::{
    Capability, Error, Platform, PlatformCapabilities, ProcessArchitecture, ProcessId, ProcessInfo,
    ProcessMemory, ProtectableMemory, Result, Support, WritableMemory,
};

use crate::memory::LinuxProcess;
use crate::parse::{self, Stat};

const PLATFORM: &str = if cfg!(target_os = "android") {
    "Android"
} else {
    "Linux"
};

#[derive(Debug, Clone, Copy, Default)]
pub struct LinuxPlatform;

impl Platform for LinuxPlatform {
    fn capabilities(&self) -> PlatformCapabilities {
        let capabilities = PlatformCapabilities::new(PLATFORM).with(
            Capability::ProtectionChange,
            Support::Unsupported {
                reason: NO_REMOTE_MPROTECT.into(),
            },
        );
        if !proc_is_mounted() {
            let missing = || Support::Unsupported {
                reason: NO_PROC.into(),
            };
            return capabilities
                .with(Capability::ProcessEnumeration, missing())
                .with(Capability::RegionInspection, missing())
                .with(Capability::PermissionInspection, missing())
                .with(Capability::MemoryReading, missing())
                .with(Capability::MemoryWriting, missing());
        }
        let maps = || Support::Restricted {
            backend: "/proc/<pid>/maps".into(),
            condition: "the kernel's ptrace check must allow looking at the process, \
                        which usually means the same user or root"
                .into(),
        };
        capabilities
            .with(
                Capability::ProcessEnumeration,
                Support::Restricted {
                    backend: "/proc".into(),
                    condition: "processes hidden by hidepid, a container or a sandbox \
                                are not listed"
                        .into(),
                },
            )
            .with(Capability::RegionInspection, maps())
            .with(Capability::PermissionInspection, maps())
            .with(
                Capability::MemoryReading,
                Support::Restricted {
                    backend: "process_vm_readv".into(),
                    condition: read_condition(),
                },
            )
            .with(
                Capability::MemoryWriting,
                Support::Restricted {
                    backend: "process_vm_writev".into(),
                    condition: read_condition(),
                },
            )
    }

    fn processes(&self) -> Result<Vec<ProcessInfo>> {
        if !proc_is_mounted() {
            return Err(no_proc(Capability::ProcessEnumeration));
        }
        let users = users();
        let mut processes: Vec<ProcessInfo> = fs::read_dir("/proc")
            .map_err(|error| Error::os("list processes", error))?
            .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
            // A process that is gone by now does not belong in the list.
            .filter_map(|pid| info(ProcessId::new(pid), &users).ok())
            .collect();
        processes.sort_unstable_by_key(|process| process.pid);
        Ok(processes)
    }

    fn process(&self, pid: ProcessId) -> Result<ProcessInfo> {
        if !proc_is_mounted() {
            return Err(no_proc(Capability::ProcessEnumeration));
        }
        info(pid, &users())
    }

    fn attach(&self, pid: ProcessId) -> Result<Box<dyn ProcessMemory>> {
        let info = self.process(pid)?;
        Ok(Box::new(LinuxProcess::open(info)?))
    }

    fn attach_writable(&self, pid: ProcessId) -> Result<Box<dyn WritableMemory>> {
        // The kernel checks reading and writing in the same way.
        let info = self.process(pid)?;
        Ok(Box::new(LinuxProcess::open(info)?))
    }

    fn attach_protectable(&self, _pid: ProcessId) -> Result<Box<dyn ProtectableMemory>> {
        Err(Error::Unsupported {
            capability: Capability::ProtectionChange,
            platform: PLATFORM.into(),
            reason: NO_REMOTE_MPROTECT.into(),
        })
    }
}

const NO_REMOTE_MPROTECT: &str = "mprotect only works on the calling process, and the kernel \
                                  has no call to change another one";

const NO_PROC: &str = "/proc is not mounted";

fn no_proc(capability: Capability) -> Error {
    Error::Unsupported {
        capability,
        platform: PLATFORM.into(),
        reason: NO_PROC.into(),
    }
}

fn proc_is_mounted() -> bool {
    Path::new("/proc/self/stat").exists()
}

pub(crate) fn proc_file(pid: ProcessId, name: &str) -> PathBuf {
    PathBuf::from(format!("/proc/{pid}/{name}"))
}

/// What has to hold for a read to be allowed, given the current Yama setting.
pub(crate) fn read_condition() -> String {
    let scope = fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope").ok();
    match scope.as_deref().map(str::trim) {
        Some("1") => {
            "Yama only allows reading descendants of MemForge unless it runs as root \
             or has CAP_SYS_PTRACE (kernel.yama.ptrace_scope is 1)"
        }
        Some("2") => {
            "Yama requires root or CAP_SYS_PTRACE (kernel.yama.ptrace_scope is 2)"
        }
        Some("3") => "Yama forbids reading any process (kernel.yama.ptrace_scope is 3)",
        _ => "the process must belong to the same user, unless MemForge runs as root or has CAP_SYS_PTRACE",
    }
    .into()
}

/// Reads metadata. Everything except the stat file is optional.
fn info(pid: ProcessId, users: &HashMap<u32, String>) -> Result<ProcessInfo> {
    let text = read_lossy(&proc_file(pid, "stat")).map_err(|error| {
        // Reading fails with ESRCH if the process exits after the file opened.
        if error.kind() == io::ErrorKind::NotFound || error.raw_os_error() == Some(libc::ESRCH) {
            Error::ProcessNotFound(pid)
        } else {
            Error::os(format!("inspect process {pid}"), error)
        }
    })?;
    let stat = Stat::parse(&text).ok_or_else(|| {
        Error::os(
            format!("inspect process {pid}"),
            io::Error::from(io::ErrorKind::InvalidData),
        )
    })?;
    let path = fs::read_link(proc_file(pid, "exe"))
        .ok()
        .map(|path| path.to_string_lossy().into_owned());
    let owner = read_lossy(&proc_file(pid, "status"))
        .ok()
        .and_then(|status| parse::uid(&status))
        .map(|uid| users.get(&uid).cloned().unwrap_or_else(|| uid.to_string()));
    let name = stat.full_name(path.as_deref());
    Ok(ProcessInfo {
        parent_pid: Some(ProcessId::new(stat.parent_pid)),
        path,
        architecture: architecture(pid),
        owner,
        start_time: Some(stat.start_time),
        ..ProcessInfo::new(pid, name)
    })
}

fn architecture(pid: ProcessId) -> Option<ProcessArchitecture> {
    let mut header = [0; 20];
    // Opening the link works even if the program file was deleted.
    File::open(proc_file(pid, "exe"))
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    parse::elf_architecture(&header)
}

fn users() -> HashMap<u32, String> {
    let passwd = read_lossy(Path::new("/etc/passwd")).unwrap_or_default();
    parse::users(&passwd).collect()
}

/// Names and paths can hold any bytes, so invalid UTF-8 must not be an error.
pub(crate) fn read_lossy(path: &Path) -> io::Result<String> {
    Ok(String::from_utf8_lossy(&fs::read(path)?).into_owned())
}

//! Process description, identity and filtering.

use std::fmt;

use crate::address::PointerWidth;
use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProcessId(u32);

impl ProcessId {
    pub const fn new(pid: u32) -> Self {
        Self(pid)
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for ProcessId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Instruction set a process runs as. For a process under emulation or a
/// compatibility layer this is the emulated one, not that of the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProcessArchitecture {
    X86,
    X86_64,
    Arm,
    Arm64,
    Riscv64,
}

impl ProcessArchitecture {
    pub const fn pointer_width(self) -> PointerWidth {
        match self {
            Self::X86 | Self::Arm => PointerWidth::Bits32,
            Self::X86_64 | Self::Arm64 | Self::Riscv64 => PointerWidth::Bits64,
        }
    }
}

impl fmt::Display for ProcessArchitecture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::X86 => "x86",
            Self::X86_64 => "x86_64",
            Self::Arm => "arm",
            Self::Arm64 => "arm64",
            Self::Riscv64 => "riscv64",
        })
    }
}

/// What is known about a process. Details the OS did not reveal are `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: ProcessId,
    pub parent_pid: Option<ProcessId>,
    pub name: String,
    pub path: Option<String>,
    pub architecture: Option<ProcessArchitecture>,
    pub owner: Option<String>,
    /// See [`ProcessIdentity::start_time`].
    pub start_time: Option<u64>,
}

impl ProcessInfo {
    pub fn new(pid: ProcessId, name: impl Into<String>) -> Self {
        Self {
            pid,
            parent_pid: None,
            name: name.into(),
            path: None,
            architecture: None,
            owner: None,
            start_time: None,
        }
    }

    /// Size of a pointer in the process. Fails if its architecture is unknown.
    pub fn pointer_width(&self) -> Result<PointerWidth> {
        let architecture = self.architecture.ok_or_else(|| {
            Error::InvalidInput(
                "the size of a pointer is unknown, because the architecture of the process is"
                    .into(),
            )
        })?;
        Ok(architecture.pointer_width())
    }

    pub fn identity(&self) -> ProcessIdentity {
        ProcessIdentity {
            pid: self.pid,
            name: self.name.clone(),
            start_time: self.start_time,
        }
    }
}

/// Identifies one run of a process.
///
/// A pid alone is not enough because the OS hands it out again once the
/// process has exited.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProcessIdentity {
    pub pid: ProcessId,
    pub name: String,
    /// When the process started, in units chosen by the platform. Values are
    /// only comparable with others from the same platform and boot.
    pub start_time: Option<u64>,
}

/// Whether two identities refer to the same run of a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityMatch {
    Same,
    Different,
    /// Nothing contradicts it, but without start times pid reuse cannot be
    /// ruled out.
    Unverifiable,
}

impl ProcessIdentity {
    pub fn compare(&self, other: &Self) -> IdentityMatch {
        if self.pid != other.pid {
            return IdentityMatch::Different;
        }
        match (self.start_time, other.start_time) {
            // A process can rename itself, so the name does not matter here.
            (Some(a), Some(b)) if a == b => IdentityMatch::Same,
            (Some(_), Some(_)) => IdentityMatch::Different,
            _ if self.name != other.name => IdentityMatch::Different,
            _ => IdentityMatch::Unverifiable,
        }
    }
}

impl fmt::Display for ProcessIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (pid {})", self.name, self.pid)
    }
}

/// Selects processes. An empty filter matches everything.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessFilter {
    /// Case-insensitive substring of the name or path, or an exact pid.
    pub text: Option<String>,
    /// Case-insensitive substring of the owner.
    pub owner: Option<String>,
}

impl ProcessFilter {
    pub fn matches(&self, process: &ProcessInfo) -> bool {
        let text = self.text.as_deref().is_none_or(|needle| {
            contains(&process.name, needle)
                || process
                    .path
                    .as_deref()
                    .is_some_and(|path| contains(path, needle))
                || needle.trim().parse() == Ok(process.pid.get())
        });
        let owner = self.owner.as_deref().is_none_or(|needle| {
            process
                .owner
                .as_deref()
                .is_some_and(|owner| contains(owner, needle))
        });
        text && owner
    }
}

fn contains(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ProcessInfo {
        ProcessInfo {
            path: Some("/usr/bin/Editor".into()),
            owner: Some("alice".into()),
            start_time: Some(10),
            ..ProcessInfo::new(ProcessId::new(42), "editor")
        }
    }

    fn by_text(text: &str) -> ProcessFilter {
        ProcessFilter {
            text: Some(text.into()),
            ..Default::default()
        }
    }

    #[test]
    fn filter_matches_name_path_and_pid() {
        let process = sample();
        assert!(ProcessFilter::default().matches(&process));
        assert!(by_text("EDIT").matches(&process));
        assert!(by_text("usr/bin").matches(&process));
        assert!(by_text("42").matches(&process));
        assert!(!by_text("4").matches(&process));
    }

    #[test]
    fn owner_filter_rejects_an_unknown_owner() {
        let filter = ProcessFilter {
            owner: Some("ali".into()),
            ..Default::default()
        };
        assert!(filter.matches(&sample()));
        assert!(!filter.matches(&ProcessInfo::new(ProcessId::new(1), "init")));
    }

    #[test]
    fn start_time_decides_identity() {
        let original = sample().identity();
        let renamed = ProcessIdentity {
            name: "other".into(),
            ..original.clone()
        };
        let reused = ProcessIdentity {
            start_time: Some(99),
            ..original.clone()
        };
        assert_eq!(original.compare(&renamed), IdentityMatch::Same);
        assert_eq!(original.compare(&reused), IdentityMatch::Different);
    }

    #[test]
    fn identity_without_start_time_is_not_confirmed() {
        let original = sample().identity();
        let unknown = ProcessIdentity {
            start_time: None,
            ..original.clone()
        };
        let renamed = ProcessIdentity {
            name: "other".into(),
            ..unknown.clone()
        };
        assert_eq!(original.compare(&unknown), IdentityMatch::Unverifiable);
        assert_eq!(original.compare(&renamed), IdentityMatch::Different);
    }

    #[test]
    fn architecture_determines_pointer_width() {
        assert_eq!(ProcessArchitecture::X86.pointer_width().bytes(), 4);
        assert_eq!(ProcessArchitecture::Arm64.pointer_width().bytes(), 8);
    }
}

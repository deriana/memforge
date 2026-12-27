//! Capability reporting.
//!
//! Operating systems differ in what they allow, so a backend states what it
//! can do instead of the engine assuming every platform behaves the same.

use std::fmt;

/// Something a platform backend may be able to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    ProcessEnumeration,
    RegionInspection,
    PermissionInspection,
    MemoryReading,
    MemoryWriting,
}

impl Capability {
    pub const ALL: [Self; 5] = [
        Self::ProcessEnumeration,
        Self::RegionInspection,
        Self::PermissionInspection,
        Self::MemoryReading,
        Self::MemoryWriting,
    ];
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::ProcessEnumeration => "process enumeration",
            Self::RegionInspection => "memory region inspection",
            Self::PermissionInspection => "memory permission inspection",
            Self::MemoryReading => "memory reading",
            Self::MemoryWriting => "memory writing",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Support {
    /// `backend` names the API that provides the capability.
    Available {
        backend: String,
    },
    /// Works, but only under the stated condition.
    Restricted {
        backend: String,
        condition: String,
    },
    Unsupported {
        reason: String,
    },
}

impl Support {
    pub fn is_usable(&self) -> bool {
        !matches!(self, Self::Unsupported { .. })
    }
}

/// What a platform backend supports.
///
/// Every capability has an entry from the start: anything a backend does not
/// declare is reported as unsupported rather than silently missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformCapabilities {
    platform: String,
    entries: [(Capability, Support); Capability::ALL.len()],
}

impl PlatformCapabilities {
    pub fn new(platform: impl Into<String>) -> Self {
        let entries = Capability::ALL.map(|capability| {
            let reason = match capability {
                Capability::MemoryWriting => "MemForge is read-only",
                _ => "not implemented by this backend",
            };
            (
                capability,
                Support::Unsupported {
                    reason: reason.into(),
                },
            )
        });
        Self {
            platform: platform.into(),
            entries,
        }
    }

    #[must_use]
    pub fn with(mut self, capability: Capability, support: Support) -> Self {
        for entry in &mut self.entries {
            if entry.0 == capability {
                entry.1 = support.clone();
            }
        }
        self
    }

    pub fn platform(&self) -> &str {
        &self.platform
    }

    pub fn get(&self, capability: Capability) -> &Support {
        self.iter()
            .find_map(|(entry, support)| (entry == capability).then_some(support))
            .expect("every capability has an entry")
    }

    pub fn iter(&self) -> impl Iterator<Item = (Capability, &Support)> {
        self.entries
            .iter()
            .map(|(capability, support)| (*capability, support))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undeclared_capabilities_are_unsupported() {
        let capabilities = PlatformCapabilities::new("test");
        assert_eq!(capabilities.iter().count(), Capability::ALL.len());
        for capability in Capability::ALL {
            assert!(!capabilities.get(capability).is_usable(), "{capability}");
        }
    }

    #[test]
    fn declaring_affects_only_that_capability() {
        let support = Support::Restricted {
            backend: "api".into(),
            condition: "same user".into(),
        };
        let capabilities =
            PlatformCapabilities::new("test").with(Capability::MemoryReading, support.clone());
        assert_eq!(capabilities.get(Capability::MemoryReading), &support);
        assert!(capabilities.get(Capability::MemoryReading).is_usable());
        assert!(!capabilities.get(Capability::MemoryWriting).is_usable());
    }
}

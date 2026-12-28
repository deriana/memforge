//! Memory regions and filtering.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use crate::address::AddressRange;
use crate::error::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct MemoryPermissions {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}

impl MemoryPermissions {
    pub const NONE: Self = Self::new(false, false, false);
    pub const READ: Self = Self::new(true, false, false);
    pub const READ_WRITE: Self = Self::new(true, true, false);
    pub const READ_EXECUTE: Self = Self::new(true, false, true);

    pub const fn new(read: bool, write: bool, execute: bool) -> Self {
        Self {
            read,
            write,
            execute,
        }
    }
}

/// Formats as `rwx`, with `-` for a missing permission.
impl fmt::Display for MemoryPermissions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let flag = |set, name| if set { name } else { '-' };
        let text: String = [
            flag(self.read, 'r'),
            flag(self.write, 'w'),
            flag(self.execute, 'x'),
        ]
        .iter()
        .collect();
        f.pad(&text)
    }
}

/// Accepts the letters `r`, `w` and `x` with any number of `-`, or `none`.
impl FromStr for MemoryPermissions {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        let mut permissions = Self::NONE;
        if text == "none" {
            return Ok(permissions);
        }
        for letter in text.chars() {
            match letter {
                'r' => permissions.read = true,
                'w' => permissions.write = true,
                'x' => permissions.execute = true,
                '-' => {}
                _ => return Err(invalid_permissions(text)),
            }
        }
        if text.is_empty() {
            return Err(invalid_permissions(text));
        }
        Ok(permissions)
    }
}

fn invalid_permissions(text: &str) -> Error {
    Error::InvalidInput(format!(
        "{text:?} is not a protection; write it like r--, rw- or none"
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryState {
    Committed,
    /// Address space is set aside but has no storage behind it.
    Reserved,
}

impl fmt::Display for MemoryState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::Committed => "committed",
            Self::Reserved => "reserved",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryType {
    /// Memory without a file behind it, such as heaps and stacks.
    Anonymous,
    /// A mapped file or shared memory section.
    Mapped,
    /// Part of a loaded executable or library.
    Image,
    Unknown,
}

impl fmt::Display for MemoryType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::Anonymous => "anonymous",
            Self::Mapped => "mapped",
            Self::Image => "image",
            Self::Unknown => "unknown",
        })
    }
}

/// A contiguous mapping in the target process.
///
/// This is an observation, not a guarantee: the target may change or remove
/// the mapping at any moment after it was listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryRegion {
    pub range: AddressRange,
    pub state: MemoryState,
    pub memory_type: MemoryType,
    pub permissions: MemoryPermissions,
    /// What the memory was allocated with, if the platform says.
    pub initial_permissions: Option<MemoryPermissions>,
    /// Whether the first write to a page gives the process a copy of its own.
    /// `None` when the platform does not say.
    pub copy_on_write: Option<bool>,
    /// `None` when the platform does not say.
    pub shared: Option<bool>,
    /// Touching the region raises a fault in the target, as with guard pages
    /// on Windows.
    pub guarded: bool,
    /// File or module behind the mapping.
    pub backing: Option<String>,
    /// Name the OS gives to a mapping without a file, such as `[heap]`.
    pub label: Option<String>,
}

impl MemoryRegion {
    /// A committed region about which nothing else is known.
    pub fn new(range: AddressRange, permissions: MemoryPermissions) -> Self {
        Self {
            range,
            state: MemoryState::Committed,
            memory_type: MemoryType::Unknown,
            permissions,
            initial_permissions: None,
            copy_on_write: None,
            shared: None,
            guarded: false,
            backing: None,
            label: None,
        }
    }

    /// Whether a read is worth attempting. It can still fail.
    pub fn is_readable(&self) -> bool {
        self.state == MemoryState::Committed && self.permissions.read && !self.guarded
    }

    /// The most specific name available for display.
    pub fn name(&self) -> Option<&str> {
        self.backing.as_deref().or(self.label.as_deref())
    }
}

/// How the regions of a process differ between two moments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegionChanges {
    /// Regions that start where none started before.
    pub added: Vec<MemoryRegion>,
    /// Regions whose start address is no longer the start of one.
    pub removed: Vec<MemoryRegion>,
    /// Regions that start at the same address but differ otherwise, as they
    /// were before and after.
    pub altered: Vec<(MemoryRegion, MemoryRegion)>,
}

impl RegionChanges {
    /// Compares two lists that are in ascending address order.
    pub fn between(old: &[MemoryRegion], new: &[MemoryRegion]) -> Self {
        let mut changes = Self::default();
        let (mut old, mut new) = (old.iter().peekable(), new.iter().peekable());
        loop {
            let order = match (old.peek(), new.peek()) {
                (Some(a), Some(b)) => a.range.start().cmp(&b.range.start()),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => return changes,
            };
            match order {
                Ordering::Less => changes.removed.extend(old.next().cloned()),
                Ordering::Greater => changes.added.extend(new.next().cloned()),
                Ordering::Equal => {
                    if let (Some(before), Some(after)) = (old.next(), new.next())
                        && before != after
                    {
                        changes.altered.push((before.clone(), after.clone()));
                    }
                }
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.altered.is_empty()
    }
}

/// Selects regions. Every condition that is set has to hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegionFilter {
    pub readable: bool,
    pub writable: bool,
    pub executable: bool,
    /// Only mappings known not to be shared.
    pub private: bool,
    /// Only mappings backed by a file or module.
    pub module: bool,
    /// Only mappings with exactly these permissions.
    pub permissions: Option<MemoryPermissions>,
    /// Case-insensitive substring of the region's name.
    pub name: Option<String>,
}

impl RegionFilter {
    pub fn matches(&self, region: &MemoryRegion) -> bool {
        (!self.readable || region.permissions.read)
            && (!self.writable || region.permissions.write)
            && (!self.executable || region.permissions.execute)
            && (!self.private || region.shared == Some(false))
            && (!self.module || region.backing.is_some())
            && self
                .permissions
                .is_none_or(|permissions| region.permissions == permissions)
            && self.name.as_deref().is_none_or(|needle| {
                region
                    .name()
                    .is_some_and(|name| name.to_lowercase().contains(&needle.to_lowercase()))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::address::MemoryAddress;

    fn region(start: u64, permissions: MemoryPermissions) -> MemoryRegion {
        let range = AddressRange::new(MemoryAddress::new(start), 0x1000).unwrap();
        MemoryRegion::new(range, permissions)
    }

    fn module() -> MemoryRegion {
        MemoryRegion {
            memory_type: MemoryType::Image,
            shared: Some(false),
            backing: Some("/usr/lib/libC.so".into()),
            ..region(0x1000, MemoryPermissions::READ_EXECUTE)
        }
    }

    fn heap() -> MemoryRegion {
        MemoryRegion {
            memory_type: MemoryType::Anonymous,
            shared: Some(false),
            label: Some("[heap]".into()),
            ..region(0x8000, MemoryPermissions::READ_WRITE)
        }
    }

    #[test]
    fn empty_filter_matches_everything() {
        assert!(RegionFilter::default().matches(&module()));
        assert!(RegionFilter::default().matches(&region(0, MemoryPermissions::NONE)));
    }

    #[test]
    fn permission_filters_combine() {
        let read_write = RegionFilter {
            readable: true,
            writable: true,
            ..Default::default()
        };
        assert!(read_write.matches(&heap()));
        assert!(!read_write.matches(&module()));

        let executable = RegionFilter {
            executable: true,
            ..Default::default()
        };
        assert!(executable.matches(&module()));
        assert!(!executable.matches(&heap()));

        let exact = RegionFilter {
            permissions: Some(MemoryPermissions::READ),
            ..Default::default()
        };
        assert!(exact.matches(&region(0, MemoryPermissions::READ)));
        assert!(!exact.matches(&heap()));
    }

    #[test]
    fn module_and_name_filters() {
        let modules = RegionFilter {
            module: true,
            ..Default::default()
        };
        assert!(modules.matches(&module()));
        assert!(!modules.matches(&heap()));

        let named = |name: &str| RegionFilter {
            name: Some(name.into()),
            ..Default::default()
        };
        assert!(named("LIBC").matches(&module()));
        assert!(named("heap").matches(&heap()));
        assert!(!named("").matches(&region(0, MemoryPermissions::READ)));
    }

    #[test]
    fn private_filter_needs_positive_knowledge() {
        let filter = RegionFilter {
            private: true,
            ..Default::default()
        };
        assert!(filter.matches(&heap()));
        for shared in [None, Some(true)] {
            assert!(!filter.matches(&MemoryRegion { shared, ..heap() }));
        }
    }

    #[test]
    fn guarded_reserved_and_protected_regions_are_not_readable() {
        assert!(heap().is_readable());
        assert!(
            !MemoryRegion {
                guarded: true,
                ..heap()
            }
            .is_readable()
        );
        assert!(
            !MemoryRegion {
                state: MemoryState::Reserved,
                ..heap()
            }
            .is_readable()
        );
        assert!(!region(0, MemoryPermissions::NONE).is_readable());
    }

    #[test]
    fn permissions_format_like_ls() {
        assert_eq!(MemoryPermissions::READ_EXECUTE.to_string(), "r-x");
        assert_eq!(format!("{:>5}", MemoryPermissions::NONE), "  ---");
        for text in ["---", "r--", "rw-", "r-x", "rwx"] {
            let parsed: MemoryPermissions = text.parse().unwrap();
            assert_eq!(parsed.to_string(), text);
        }
        assert_eq!(
            "none".parse::<MemoryPermissions>().unwrap(),
            MemoryPermissions::NONE
        );
        assert_eq!(
            "rw".parse::<MemoryPermissions>().unwrap(),
            MemoryPermissions::READ_WRITE
        );
        assert!("".parse::<MemoryPermissions>().is_err());
        assert!("read".parse::<MemoryPermissions>().is_err());
    }

    #[test]
    fn changes_between_two_layouts() {
        let region = |start, size, permissions| {
            let range = AddressRange::new(crate::MemoryAddress::new(start), size).unwrap();
            MemoryRegion::new(range, permissions)
        };
        let gone = region(0x1000, 0x1000, MemoryPermissions::READ);
        let same = region(0x3000, 0x1000, MemoryPermissions::READ);
        let before = region(0x5000, 0x1000, MemoryPermissions::READ);
        let after = region(0x5000, 0x2000, MemoryPermissions::READ);
        let new = region(0x9000, 0x1000, MemoryPermissions::READ);
        let old_layout = [gone.clone(), same.clone(), before.clone()];
        let changes = RegionChanges::between(&old_layout, &[same, after.clone(), new.clone()]);
        assert_eq!(changes.removed, [gone]);
        assert_eq!(changes.added, [new]);
        assert_eq!(changes.altered, [(before, after)]);
        assert!(RegionChanges::between(&old_layout, &old_layout).is_empty());
    }
}

//! Parsers for `/proc` files. They contain no OS calls.

use memforge_core::backend::mark_images;
use memforge_core::{
    AddressRange, MemoryAddress, MemoryPermissions, MemoryRegion, MemoryType, ProcessArchitecture,
};

/// The kernel cuts process names off after this many bytes.
const MAX_COMM: usize = 15;

/// Selected fields of `/proc/<pid>/stat`.
#[derive(Debug, PartialEq, Eq)]
pub struct Stat {
    pub name: String,
    pub state: char,
    pub parent_pid: u32,
    /// Clock ticks since boot.
    pub start_time: u64,
}

impl Stat {
    pub fn parse(text: &str) -> Option<Self> {
        // The name is in parentheses and may itself contain some.
        let (head, tail) = text.rsplit_once(')')?;
        let (_, name) = head.split_once('(')?;
        let mut fields = tail.split_ascii_whitespace();
        Some(Self {
            name: name.to_owned(),
            state: fields.next()?.chars().next()?,
            parent_pid: fields.next()?.parse().ok()?,
            // Field 22 of the file. The state is field 3 and the parent 4.
            start_time: fields.nth(17)?.parse().ok()?,
        })
    }

    /// Whether the process has ended, even if its parent has yet to notice.
    pub fn has_exited(&self) -> bool {
        matches!(self.state, 'Z' | 'X' | 'x')
    }

    /// The process name, completed from the path if the kernel shortened it.
    pub fn full_name(&self, path: Option<&str>) -> String {
        path.and_then(|path| path.rsplit('/').next())
            .filter(|file| self.name.len() == MAX_COMM && file.starts_with(&self.name))
            .unwrap_or(&self.name)
            .to_owned()
    }
}

/// Real user id from `/proc/<pid>/status`.
pub fn uid(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_ascii_whitespace()
        .next()?
        .parse()
        .ok()
}

/// User ids and names from `/etc/passwd`.
pub fn users(passwd: &str) -> impl Iterator<Item = (u32, String)> {
    passwd.lines().filter_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        Some((fields.nth(1)?.parse().ok()?, name.to_owned()))
    })
}

/// Architecture from the start of an ELF file.
pub fn elf_architecture(header: &[u8]) -> Option<ProcessArchitecture> {
    let ident = header.strip_prefix(b"\x7fELF")?;
    let machine: [u8; 2] = header.get(18..20)?.try_into().ok()?;
    let machine = match ident.get(1)? {
        1 => u16::from_le_bytes(machine),
        2 => u16::from_be_bytes(machine),
        _ => return None,
    };
    // The class tells x32 from x86_64 programs, which share a machine number.
    match (ident[0], machine) {
        (1, 3) => Some(ProcessArchitecture::X86),
        (1, 40) => Some(ProcessArchitecture::Arm),
        (2, 62) => Some(ProcessArchitecture::X86_64),
        (2, 183) => Some(ProcessArchitecture::Arm64),
        (2, 243) => Some(ProcessArchitecture::Riscv64),
        _ => None,
    }
}

/// Regions from `/proc/<pid>/maps`.
///
/// The kernel produces the file piece by piece while the process runs, so a
/// line that overlaps the previous one is possible and is left out.
pub fn regions(maps: &str) -> Option<Vec<MemoryRegion>> {
    let mut regions: Vec<MemoryRegion> = Vec::new();
    for line in maps.lines() {
        let region = region(line)?;
        if regions
            .last()
            .is_none_or(|last| last.range.end() <= region.range.start())
        {
            regions.push(region);
        }
    }
    mark_images(&mut regions);
    Some(regions)
}

fn region(line: &str) -> Option<MemoryRegion> {
    let mut rest = line;
    let mut field = || {
        let (field, tail) = rest.split_once(' ').unwrap_or((rest, ""));
        rest = tail;
        field
    };
    let (start, end) = field().split_once('-')?;
    let flags = field().as_bytes();
    let (_offset, _device, _inode) = (field(), field(), field());
    // The name is padded on the left and may contain spaces.
    let name = Some(rest.trim_start_matches(' ')).filter(|name| !name.is_empty());

    let start = u64::from_str_radix(start, 16).ok()?;
    let end = u64::from_str_radix(end, 16).ok()?;
    let range = AddressRange::new(MemoryAddress::new(start), end.checked_sub(start)?).ok()?;
    let &[read, write, execute, sharing] = flags else {
        return None;
    };
    let shared = sharing == b's';
    let is_file = name.is_some_and(|name| name.starts_with('/'));
    Some(MemoryRegion {
        memory_type: if is_file || shared {
            MemoryType::Mapped
        } else {
            MemoryType::Anonymous
        },
        shared: Some(shared),
        backing: name.filter(|_| is_file).map(str::to_owned),
        label: name.filter(|_| !is_file).map(str::to_owned),
        ..MemoryRegion::new(
            range,
            MemoryPermissions::new(read == b'r', write == b'w', execute == b'x'),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_with_parentheses_in_the_name() {
        let text = "42 (a) (b c) S 7 42 42 0 -1 4194560 1 0 0 0 0 0 0 0 20 0 1 0 98765 1 2 3";
        let stat = Stat::parse(text).unwrap();
        assert_eq!(
            stat,
            Stat {
                name: "a) (b c".into(),
                state: 'S',
                parent_pid: 7,
                start_time: 98765
            }
        );
        assert!(!stat.has_exited());
        assert_eq!(Stat::parse("42 (a) S 7"), None);
        assert_eq!(Stat::parse(""), None);
    }

    #[test]
    fn shortened_names_are_completed_from_the_path() {
        let named = |name: &str| Stat {
            name: name.into(),
            state: 'S',
            parent_pid: 1,
            start_time: 1,
        };
        let path = Some("/usr/bin/a-rather-long-name");
        assert_eq!(
            named("a-rather-long-n").full_name(path),
            "a-rather-long-name"
        );
        assert_eq!(named("a-rather").full_name(path), "a-rather");
        assert_eq!(named("something-else!").full_name(path), "something-else!");
        assert_eq!(named("a-rather-long-n").full_name(None), "a-rather-long-n");
    }

    #[test]
    fn owner_lookup() {
        assert_eq!(uid("Name:\tx\nUid:\t1000\t0\t0\t0\n"), Some(1000));
        assert_eq!(uid("Name:\tx\n"), None);
        let passwd = "root:x:0:0::/root:/bin/sh\nbroken\nme:x:1000:1000::/home/me:/bin/sh\n";
        let users: Vec<_> = users(passwd).collect();
        assert_eq!(users, [(0, "root".into()), (1000, "me".into())]);
    }

    #[test]
    fn elf_headers() {
        let header = |class: u8, order: u8, machine: [u8; 2]| {
            let mut header = vec![0; 20];
            header[..6].copy_from_slice(&[0x7f, b'E', b'L', b'F', class, order]);
            header[18..].copy_from_slice(&machine);
            header
        };
        let parse = |class, order, machine| elf_architecture(&header(class, order, machine));
        assert_eq!(parse(2, 1, [62, 0]), Some(ProcessArchitecture::X86_64));
        assert_eq!(parse(2, 2, [0, 183]), Some(ProcessArchitecture::Arm64));
        assert_eq!(parse(1, 1, [3, 0]), Some(ProcessArchitecture::X86));
        // x32: 64-bit instructions with 32-bit pointers.
        assert_eq!(parse(1, 1, [62, 0]), None);
        assert_eq!(elf_architecture(b"\x7fELF\x02"), None);
        assert_eq!(elf_architecture(b"#!/bin/sh"), None);
    }

    #[test]
    fn maps_entries() {
        let maps = "\
5581c000-5581d000 r--p 00000000 08:01 131 /usr/bin/my app
5581d000-5581e000 r-xp 00001000 08:01 131 /usr/bin/my app
5581e000-55820000 rw-p 00000000 00:00 0                          [heap]
7f000000-7f001000 rw-s 00000000 00:01 9 /dev/shm/x (deleted)
7f001000-7f002000 ---p 00000000 00:00 0
ffffffffff600000-ffffffffff601000 --xp 00000000 00:00 0 [vsyscall]
";
        let regions = regions(maps).unwrap();
        assert_eq!(regions.len(), 6);

        assert_eq!(regions[0].backing.as_deref(), Some("/usr/bin/my app"));
        assert_eq!(regions[0].memory_type, MemoryType::Image);
        assert_eq!(regions[1].permissions.to_string(), "r-x");

        assert_eq!(regions[2].label.as_deref(), Some("[heap]"));
        assert_eq!(regions[2].backing, None);
        assert_eq!(regions[2].memory_type, MemoryType::Anonymous);
        assert_eq!(regions[2].range.size(), 0x2000);

        assert_eq!(regions[3].shared, Some(true));
        assert_eq!(regions[3].memory_type, MemoryType::Mapped);
        assert_eq!(regions[4].name(), None);
        assert_eq!(regions[5].range.start().get(), 0xffff_ffff_ff60_0000);
    }

    #[test]
    fn overlapping_and_malformed_lines() {
        let overlapping = "1000-3000 r--p 0 0:0 0\n2000-4000 r--p 0 0:0 0\n";
        assert_eq!(regions(overlapping).unwrap().len(), 1);
        for line in [
            "zz",
            "2000-1000 r--p 0 0:0 0",
            "1000-1000 r--p 0 0:0 0",
            "1000-2000 r- 0",
        ] {
            assert_eq!(regions(line), None, "accepted {line:?}");
        }
    }
}

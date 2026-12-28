//! An in-memory process for tests and benchmarks.

use std::collections::BTreeMap;
use std::sync::RwLock;
use std::time::Duration;

use memforge_core::{
    AddressRange, Error, MemoryAddress, MemoryPermissions, MemoryRegion, MemoryType,
    ProcessArchitecture, ProcessId, ProcessInfo, ProcessMemory, Result,
};

const PAGE: u64 = 0x1000;

pub struct FakeProcess {
    info: ProcessInfo,
    segments: RwLock<Vec<(u64, Vec<u8>)>>,
    exited: RwLock<bool>,
    delay: RwLock<Duration>,
    /// By page. All others are readable and writable.
    protection: RwLock<BTreeMap<u64, MemoryPermissions>>,
    /// A page whose protection cannot be changed.
    locked: RwLock<Option<u64>>,
    /// Files behind mappings, by the start of the mapping.
    modules: RwLock<BTreeMap<u64, String>>,
}

#[allow(dead_code)] // each test and benchmark uses a part of it
impl FakeProcess {
    pub fn new() -> Self {
        Self::with_start_time(1)
    }

    pub fn with_start_time(start_time: u64) -> Self {
        Self {
            info: ProcessInfo {
                start_time: Some(start_time),
                architecture: Some(ProcessArchitecture::X86_64),
                ..ProcessInfo::new(ProcessId::new(7), "fake")
            },
            segments: RwLock::default(),
            exited: RwLock::default(),
            delay: RwLock::default(),
            protection: RwLock::default(),
            locked: RwLock::default(),
            modules: RwLock::default(),
        }
    }

    /// Adds a mapping. Mappings must not overlap.
    pub fn map(self, address: u64, data: Vec<u8>) -> Self {
        self.segments.write().unwrap().push((address, data));
        self.segments
            .write()
            .unwrap()
            .sort_by_key(|(base, _)| *base);
        self
    }

    /// Makes a mapping part of a program or library.
    pub fn name_module(&self, address: u64, path: &str) {
        self.modules.write().unwrap().insert(address, path.into());
    }

    pub fn write(&self, address: u64, bytes: &[u8]) {
        let written = self.write_mapped(address, bytes);
        assert_eq!(written, bytes.len(), "write to unmapped memory");
    }

    /// Writes up to the first byte that is not mapped.
    pub fn write_mapped(&self, address: u64, bytes: &[u8]) -> usize {
        let mut segments = self.segments.write().unwrap();
        for (index, byte) in bytes.iter().enumerate() {
            let address = address + index as u64;
            let segment = segments
                .iter_mut()
                .find(|(base, data)| (*base..*base + data.len() as u64).contains(&address));
            let Some((base, data)) = segment else {
                return index;
            };
            data[(address - *base) as usize] = *byte;
        }
        bytes.len()
    }

    pub fn unmap(&self, address: u64) {
        self.segments
            .write()
            .unwrap()
            .retain(|(base, _)| *base != address);
    }

    /// Changes whole pages, like the process itself would.
    pub fn set_protection(&self, range: AddressRange, permissions: MemoryPermissions) {
        let mut protection = self.protection.write().unwrap();
        for page in range.start().get() / PAGE..range.end().get().div_ceil(PAGE) {
            protection.insert(page * PAGE, permissions);
        }
    }

    pub fn lock_protection(&self, page: u64) {
        *self.locked.write().unwrap() = Some(page);
    }

    pub fn unlock_protection(&self) {
        *self.locked.write().unwrap() = None;
    }

    /// Changes the protection for another process.
    pub fn protect(&self, range: AddressRange, permissions: MemoryPermissions) -> Result<()> {
        let locked = *self.locked.read().unwrap();
        if locked.is_some_and(|page| range.contains(MemoryAddress::new(page))) {
            return Err(Error::ProtectionUnchanged {
                range,
                reason: "it is locked".into(),
            });
        }
        self.set_protection(range, permissions);
        Ok(())
    }

    /// Makes every read take at least this long.
    pub fn slow_down(&self, delay: Duration) {
        *self.delay.write().unwrap() = delay;
    }

    pub fn exit(&self) {
        *self.exited.write().unwrap() = true;
    }
}

impl ProcessMemory for FakeProcess {
    fn process(&self) -> &ProcessInfo {
        &self.info
    }

    fn regions(&self) -> Result<Vec<MemoryRegion>> {
        let protection = self.protection.read().unwrap();
        let modules = self.modules.read().unwrap();
        let mut regions: Vec<MemoryRegion> = Vec::new();
        for (base, data) in self.segments.read().unwrap().iter() {
            let end = base + data.len() as u64;
            let mut start = *base;
            while start < end {
                // Up to the next page with a protection of its own.
                let page = start / PAGE * PAGE;
                let own = protection.get(&page).copied();
                let next = match own {
                    Some(_) => page + PAGE,
                    None => protection
                        .range(page..)
                        .next()
                        .map_or(end, |(page, _)| *page),
                };
                let next = next.min(end);
                let range = AddressRange::new(MemoryAddress::new(start), next - start)?;
                let permissions = own.unwrap_or(MemoryPermissions::READ_WRITE);
                let mut region = MemoryRegion::new(range, permissions);
                if let Some(path) = modules.get(base) {
                    region.memory_type = MemoryType::Image;
                    region.backing = Some(path.clone());
                }
                regions.push(region);
                start = next;
            }
        }
        Ok(regions)
    }

    fn read(&self, address: MemoryAddress, buffer: &mut [u8]) -> Result<usize> {
        let delay = *self.delay.read().unwrap();
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        if *self.exited.read().unwrap() {
            return Err(Error::ProcessExited(self.info.pid));
        }
        let segments = self.segments.read().unwrap();
        let mut count = 0;
        for (base, data) in segments.iter() {
            let current = address.get() + count as u64;
            if count < buffer.len() && (*base..*base + data.len() as u64).contains(&current) {
                let source = &data[(current - base) as usize..];
                let len = source.len().min(buffer.len() - count);
                buffer[count..count + len].copy_from_slice(&source[..len]);
                count += len;
            }
        }
        if count == 0 && !buffer.is_empty() {
            let range = AddressRange::new(address, buffer.len() as u64)?;
            return Err(Error::Unreadable(range));
        }
        Ok(count)
    }
}

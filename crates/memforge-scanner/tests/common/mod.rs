//! An in-memory process for tests and benchmarks.

use std::sync::RwLock;
use std::time::Duration;

use memforge_core::{
    AddressRange, Error, MemoryAddress, MemoryPermissions, MemoryRegion, ProcessId, ProcessInfo,
    ProcessMemory, Result,
};

pub struct FakeProcess {
    info: ProcessInfo,
    segments: RwLock<Vec<(u64, Vec<u8>)>>,
    exited: RwLock<bool>,
    delay: RwLock<Duration>,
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
                ..ProcessInfo::new(ProcessId::new(7), "fake")
            },
            segments: RwLock::default(),
            exited: RwLock::default(),
            delay: RwLock::default(),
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
        self.segments
            .read()
            .unwrap()
            .iter()
            .map(|(base, data)| {
                let range = AddressRange::new(MemoryAddress::new(*base), data.len() as u64)?;
                Ok(MemoryRegion::new(range, MemoryPermissions::READ_WRITE))
            })
            .collect()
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

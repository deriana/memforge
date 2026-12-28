//! A program in memory with a module and a heap.

#![allow(dead_code)] // each test and benchmark uses a part of it

#[path = "../../../memforge-scanner/tests/common/mod.rs"]
mod process;

use memforge_core::{
    MemoryAddress, MemoryRegion, MemoryType, ProcessArchitecture, ProcessInfo, ProcessMemory,
    Result,
};
use memforge_pointer::Layout;
use process::FakeProcess;

/// Two pages of the program, of which the second holds its variables.
pub const MODULE: u64 = 0x40_0000;
pub const LIBRARY: u64 = 0x50_0000;
pub const HEAP: u64 = 0x100_0000;

pub struct Program {
    memory: FakeProcess,
    info: ProcessInfo,
    module: u64,
    /// By the start of the region.
    pub names: Vec<(u64, &'static str)>,
}

impl Program {
    pub fn new(heap: usize) -> Self {
        Self::at(MODULE, HEAP, heap)
    }

    /// The same program, loaded elsewhere.
    pub fn at(module: u64, heap_start: u64, heap: usize) -> Self {
        let mut start = vec![0; 0x2000];
        start[..2].copy_from_slice(b"MZ");
        let memory = FakeProcess::new()
            .map(module, start)
            .map(LIBRARY, vec![0; 0x1000])
            .map(heap_start, vec![0; heap]);
        let mut info = memory.process().clone();
        info.architecture = Some(ProcessArchitecture::X86_64);
        Self {
            memory,
            info,
            module,
            names: vec![(module, "C:\\games\\Game.exe"), (LIBRARY, "/lib/other.so")],
        }
    }

    pub fn with_architecture(mut self, architecture: Option<ProcessArchitecture>) -> Self {
        self.info.architecture = architecture;
        self
    }

    pub fn pointer(&self, address: u64, value: u64) {
        self.memory.write(address, &value.to_ne_bytes());
    }

    pub fn write(&self, address: u64, bytes: &[u8]) {
        self.memory.write(address, bytes);
    }

    pub fn exit(&self) {
        self.memory.exit();
    }

    pub fn module(&self) -> u64 {
        self.module
    }

    pub fn regions(&self) -> Vec<MemoryRegion> {
        ProcessMemory::regions(self).unwrap()
    }

    pub fn layout(&self) -> Layout {
        Layout::new(self).unwrap()
    }
}

impl ProcessMemory for Program {
    fn process(&self) -> &ProcessInfo {
        &self.info
    }

    fn regions(&self) -> Result<Vec<MemoryRegion>> {
        let mut regions = self.memory.regions()?;
        for region in &mut regions {
            let start = region.range.start().get();
            region.memory_type = MemoryType::Anonymous;
            if let Some((_, name)) = self.names.iter().find(|(address, _)| *address == start) {
                region.memory_type = MemoryType::Image;
                region.backing = Some((*name).into());
            }
        }
        Ok(regions)
    }

    fn read(&self, address: MemoryAddress, buffer: &mut [u8]) -> Result<usize> {
        self.memory.read(address, buffer)
    }
}

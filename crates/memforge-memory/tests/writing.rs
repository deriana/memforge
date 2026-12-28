//! Changes to a process in memory, so that every failure can be provoked.

#[path = "../../memforge-app/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use common::{FakePlatform, FakeProcess};
use memforge_core::{
    Error, MemoryAddress, MemoryPermissions, MemoryRegion, MemoryState, ProcessId, ProcessIdentity,
    ProcessInfo, ProcessMemory, Result, WritableMemory,
};
use memforge_memory::{MAX_BYTES, Verification, WriteOptions, open, write};

/// Two neighbouring regions and one apart. The second can be adjusted.
struct Target {
    process: FakeProcess,
    adjust: fn(&mut MemoryRegion),
    /// Bytes that a write gets through at most.
    limit: usize,
    /// Value that the process puts back after each write.
    restores: Option<u8>,
    writes: AtomicUsize,
}

impl Target {
    fn new() -> Self {
        Self {
            process: FakeProcess::new()
                .map(0x1000, vec![1; 0x1000])
                .map(0x2000, vec![2; 0x1000])
                .map(0x8000, vec![3; 0x1000]),
            adjust: |_| {},
            limit: usize::MAX,
            restores: None,
            writes: AtomicUsize::new(0),
        }
    }

    fn bytes(&self, address: u64, len: usize) -> Vec<u8> {
        let mut buffer = vec![0; len];
        self.process
            .read(MemoryAddress::new(address), &mut buffer)
            .unwrap();
        buffer
    }
}

impl ProcessMemory for Target {
    fn process(&self) -> &ProcessInfo {
        self.process.process()
    }

    fn regions(&self) -> Result<Vec<MemoryRegion>> {
        let mut regions = self.process.regions()?;
        (self.adjust)(&mut regions[1]);
        Ok(regions)
    }

    fn read(&self, address: MemoryAddress, buffer: &mut [u8]) -> Result<usize> {
        self.process.read(address, buffer)
    }
}

impl WritableMemory for Target {
    fn write(&self, address: MemoryAddress, data: &[u8]) -> Result<usize> {
        self.writes.fetch_add(1, Relaxed);
        let len = data.len().min(self.limit);
        self.process.write(address.get(), &data[..len]);
        if let Some(value) = self.restores {
            self.process.write(address.get(), &[value]);
        }
        Ok(len)
    }
}

fn change(target: &Target, address: u64, bytes: &[u8]) -> Result<memforge_memory::WriteReport> {
    let address = MemoryAddress::new(address);
    write(target, address, bytes, &WriteOptions::default())
}

#[test]
fn only_the_selected_bytes_change() {
    let target = Target::new();
    // Across the border of two regions.
    let report = change(&target, 0x1ffe, &[7, 8, 9]).unwrap();
    assert_eq!(report.previous, Some(vec![1, 1, 2]));
    assert_eq!(report.verification, Verification::Confirmed);
    assert_eq!(target.bytes(0x1ffd, 5), [1, 7, 8, 9, 2]);
}

#[test]
fn a_range_is_refused_as_a_whole() {
    type Adjust = fn(&mut MemoryRegion);
    let cases: [(Adjust, u64, &str); 5] = [
        (
            |region| region.permissions = MemoryPermissions::READ,
            0x1ffe,
            "protection",
        ),
        (|region| region.guarded = true, 0x1ffe, "protection"),
        (
            |region| region.state = MemoryState::Reserved,
            0x1ffe,
            "protection",
        ),
        (|region| region.shared = Some(true), 0x1ffe, "shared"),
        (|_| {}, 0x2ffe, "not mapped"),
    ];
    for (adjust, address, reason) in cases {
        let target = Target {
            adjust,
            ..Target::new()
        };
        let error = change(&target, address, &[7; 4]).unwrap_err();
        assert!(matches!(error, Error::Unwritable { .. }), "{error}");
        assert!(error.to_string().contains(reason), "{error}");
        // Not even the writable part before it may change.
        assert_eq!(target.writes.load(Relaxed), 0);
    }
}

#[test]
fn shared_memory_can_be_allowed() {
    let target = Target {
        adjust: |region| region.shared = Some(true),
        ..Target::new()
    };
    let options = WriteOptions {
        allow_shared: true,
        ..WriteOptions::default()
    };
    write(&target, MemoryAddress::new(0x2000), &[7], &options).unwrap();
    assert_eq!(target.bytes(0x2000, 1), [7]);
}

#[test]
fn an_unexpected_value_is_kept() {
    let target = Target::new();
    let with = |expected: &[u8]| WriteOptions {
        expected: Some(expected.to_vec()),
        ..WriteOptions::default()
    };
    let address = MemoryAddress::new(0x1000);
    let error = write(&target, address, &[7, 7], &with(&[1, 2])).unwrap_err();
    assert!(matches!(error, Error::Unwritable { .. }), "{error}");
    assert_eq!(target.bytes(0x1000, 2), [1, 1]);
    write(&target, address, &[7, 7], &with(&[1, 1])).unwrap();
    assert_eq!(target.bytes(0x1000, 2), [7, 7]);
}

#[test]
fn incomplete_and_undone_changes_are_reported() {
    let target = Target {
        limit: 3,
        ..Target::new()
    };
    let error = change(&target, 0x1000, &[7; 8]).unwrap_err();
    assert!(
        matches!(error, Error::PartialWrite { written: 3, .. }),
        "{error}"
    );

    let target = Target {
        restores: Some(5),
        ..Target::new()
    };
    let report = change(&target, 0x1000, &[7, 7]).unwrap();
    assert_eq!(report.verification, Verification::Different(vec![5, 7]));
}

#[test]
fn impossible_ranges_are_rejected() {
    let target = Target::new();
    assert!(change(&target, 0x1000, &[]).is_err());
    assert!(change(&target, u64::MAX - 1, &[7; 4]).is_err());
    let error = change(&target, 0x1000, &vec![0; MAX_BYTES + 1]).unwrap_err();
    assert!(matches!(error, Error::LimitExceeded(_)), "{error}");
    target.process.exit();
    assert!(change(&target, 0x1000, &[7]).is_err());
    assert_eq!(target.writes.load(Relaxed), 0);
}

#[test]
fn only_the_expected_process_is_opened() {
    let platform = FakePlatform::default();
    let memory = Arc::new(FakeProcess::with_start_time(5).map(0x1000, vec![1; 16]));
    platform.start(7, 5, Some(memory));
    let identity = |start_time| ProcessIdentity {
        pid: ProcessId::new(7),
        name: "fake".into(),
        start_time,
    };
    assert!(open(&platform, &identity(Some(5))).is_ok());
    for start_time in [Some(4), None] {
        let error = open(&platform, &identity(start_time)).err().unwrap();
        assert!(matches!(error, Error::ProcessMismatch { .. }), "{error}");
    }
}

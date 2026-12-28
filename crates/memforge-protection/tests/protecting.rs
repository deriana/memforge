//! Changes the protection of a process in memory.

#[path = "../../memforge-app/tests/common/mod.rs"]
mod common;

use std::sync::Arc;

use common::{FakePlatform, FakeProcess};
use memforge_core::{
    AddressRange, Error, MemoryAddress, MemoryPermissions, ProcessId, ProcessIdentity,
    ProcessMemory, Result,
};
use memforge_protection::{ChangeId, Protector};

const NONE: MemoryPermissions = MemoryPermissions::NONE;
const READ: MemoryPermissions = MemoryPermissions::READ;
const READ_WRITE: MemoryPermissions = MemoryPermissions::READ_WRITE;
const READ_EXECUTE: MemoryPermissions = MemoryPermissions::READ_EXECUTE;
const ALL: MemoryPermissions = MemoryPermissions::new(true, true, true);

fn range(start: u64, size: u64) -> AddressRange {
    AddressRange::new(MemoryAddress::new(start), size).unwrap()
}

fn identity(start_time: u64) -> ProcessIdentity {
    ProcessIdentity {
        pid: ProcessId::new(7),
        name: "fake".into(),
        start_time: Some(start_time),
    }
}

/// Four pages: read-write, read-only, code, read-write.
fn start() -> (Arc<FakeProcess>, FakePlatform, Protector) {
    let process = Arc::new(FakeProcess::with_start_time(5).map(0x1000, vec![0; 0x4000]));
    process.set_protection(range(0x2000, 0x1000), READ);
    process.set_protection(range(0x3000, 0x1000), READ_EXECUTE);
    let platform = FakePlatform::default();
    platform.start(7, 5, Some(process.clone()));
    let protector = Protector::open(&platform, &identity(5)).unwrap();
    (process, platform, protector)
}

fn protection(process: &FakeProcess, address: u64) -> MemoryPermissions {
    let regions = process.regions().unwrap();
    let address = MemoryAddress::new(address);
    let region = regions.iter().find(|region| region.range.contains(address));
    region.unwrap().permissions
}

fn change(protector: &Protector, range: AddressRange, to: MemoryPermissions) -> Result<ChangeId> {
    protector.apply(&protector.plan(range, to, false)?)
}

#[test]
fn whole_pages_change_and_are_restored() {
    let (process, _platform, protector) = start();
    // The last byte of one page and the first of the next.
    let plan = protector.plan(range(0x1fff, 2), NONE, false).unwrap();
    assert_eq!(plan.range, range(0x1000, 0x2000));
    let before: Vec<_> = plan.parts.iter().map(|part| part.before).collect();
    assert_eq!(before, [READ_WRITE, READ]);
    assert_eq!(protection(&process, 0x1000), READ_WRITE, "only planned");

    let id = protector.apply(&plan).unwrap();
    assert_eq!(protection(&process, 0x1000), NONE);
    assert_eq!(protection(&process, 0x2fff), NONE);
    assert_eq!(protection(&process, 0x3000), READ_EXECUTE);
    assert_eq!(protector.changes().len(), 1);

    let restored = protector.restore(id).unwrap();
    assert_eq!((restored.parts.len(), restored.skipped.len()), (2, 0));
    assert_eq!(protection(&process, 0x1000), READ_WRITE);
    assert_eq!(protection(&process, 0x2000), READ);
    assert!(protector.restore(id).is_err());
}

#[test]
fn code_cannot_be_injected() {
    let (process, _platform, protector) = start();
    for (address, requested) in [
        (0x1000, READ_EXECUTE),
        (0x1000, ALL),
        (0x3000, READ_WRITE),
        (0x3000, ALL),
    ] {
        let error = change(&protector, range(address, 1), requested).unwrap_err();
        assert!(
            matches!(error, Error::ProtectionUnchanged { .. }),
            "{error}"
        );
    }
    // Not in two steps either.
    let id = change(&protector, range(0x3000, 1), READ).unwrap();
    let error = change(&protector, range(0x3000, 1), READ_WRITE).unwrap_err();
    assert!(error.to_string().contains("restore change 1"), "{error}");
    protector.restore(id).unwrap();
    assert_eq!(protection(&process, 0x3000), READ_EXECUTE);
}

#[test]
fn impossible_changes_are_refused() {
    let (process, platform, protector) = start();
    let write_only = MemoryPermissions::new(false, true, false);
    for (range, requested, reason) in [
        (range(0x1000, 1), READ_WRITE, "already has"),
        (range(0x1000, 1), write_only, "without being readable"),
        (range(0x4fff, 2), READ, "not mapped"),
    ] {
        let error = change(&protector, range, requested).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
    let last = AddressRange::new(MemoryAddress::new(u64::MAX - 1), 1).unwrap();
    assert!(change(&protector, last, READ).is_err());
    assert!(protector.changes().is_empty());

    let error = Protector::open(&platform, &identity(6)).err().unwrap();
    assert!(matches!(error, Error::ProcessMismatch { .. }), "{error}");

    let plan = protector.plan(range(0x1000, 1), READ, false).unwrap();
    process.set_protection(range(0x1000, 0x1000), NONE);
    let error = protector.apply(&plan).unwrap_err();
    assert!(error.to_string().contains("since the plan"), "{error}");
}

#[test]
fn a_change_that_fails_halfway_is_undone() {
    let (process, _platform, protector) = start();
    process.lock_protection(0x2000);
    let error = change(&protector, range(0x1000, 0x2000), NONE).unwrap_err();
    assert!(
        matches!(error, Error::ProtectionUnchanged { .. }),
        "{error}"
    );
    assert_eq!(protection(&process, 0x1000), READ_WRITE);
    assert!(protector.changes().is_empty());
}

#[test]
fn what_the_process_changed_itself_is_left_alone() {
    let (process, _platform, protector) = start();
    change(&protector, range(0x1000, 1), READ).unwrap();
    change(&protector, range(0x2000, 1), READ_WRITE).unwrap();
    process.set_protection(range(0x1000, 0x1000), NONE);
    let restored = protector.restore_all().unwrap();
    assert_eq!(restored.skipped, [range(0x1000, 0x1000)]);
    assert_eq!(restored.parts[0].range, range(0x2000, 0x1000));
    assert_eq!(protection(&process, 0x1000), NONE);
    assert_eq!(protection(&process, 0x2000), READ);
}

#[test]
fn a_failed_restoration_can_be_repeated() {
    let (process, _platform, protector) = start();
    change(&protector, range(0x1000, 1), READ).unwrap();
    process.lock_protection(0x1000);
    assert!(protector.restore_all().is_err());
    assert_eq!(protector.changes().len(), 1);
    process.unlock_protection();
    protector.restore_all().unwrap();
    assert_eq!(protection(&process, 0x1000), READ_WRITE);
}

#[test]
fn the_end_restores_unless_told_otherwise() {
    let (process, platform, protector) = start();
    change(&protector, range(0x1000, 1), READ).unwrap();
    drop(protector);
    assert_eq!(protection(&process, 0x1000), READ_WRITE);

    let protector = Protector::open(&platform, &identity(5)).unwrap();
    change(&protector, range(0x1000, 1), READ).unwrap();
    protector.keep();
    drop(protector);
    assert_eq!(protection(&process, 0x1000), READ);
}

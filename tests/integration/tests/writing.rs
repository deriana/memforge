//! Changes the memory of the fixture process, and of no other.

#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

mod common;

use common::Fixture;
use memforge_core::{Error, MemoryAddress, Value};
use memforge_memory::{Verification, WriteOptions, open, write};
use memforge_platform::native;

#[test]
fn the_process_sees_typed_values() {
    let mut fixture = Fixture::start();
    let identity = fixture.attach().process().identity();
    let memory = open(native().as_ref(), &identity).unwrap();
    for (offset, value) in [
        (0, Value::I8(-2)),
        (100, Value::U16(0xBEEF)),
        // Not aligned, and across two pages.
        (4094, Value::I32(-123_456)),
        (200, Value::U64(u64::MAX - 1)),
        (300, Value::F32(1.5)),
        (400, Value::F64(-2.25)),
        (500, Value::Bytes(vec![1, 2, 3, 4, 5])),
    ] {
        let bytes = value.to_bytes();
        let address = fixture.buffer.checked_add(offset).unwrap();
        let before = fixture.contents(offset as usize, bytes.len());
        let report = write(memory.as_ref(), address, &bytes, &WriteOptions::default()).unwrap();
        assert_eq!(report.previous, Some(before));
        assert_eq!(report.verification, Verification::Confirmed);
        // What the process itself says, not what MemForge reads.
        assert_eq!(fixture.contents(offset as usize, bytes.len()), bytes);
    }
}

/// `WriteProcessMemory` would lift the protection without being asked to.
#[test]
fn read_only_memory_stays_as_it_is() {
    let fixture = Fixture::start();
    let memory = native().attach_writable(fixture.pid()).unwrap();
    let regions = memory.regions().unwrap();
    let code = regions
        .iter()
        .find(|region| {
            region.permissions.execute
                && !region.permissions.write
                && region.is_readable()
                && region.name().is_some()
        })
        .unwrap();
    let start = code.range.start();
    let mut before = [0; 4];
    memory.read(start, &mut before).unwrap();
    let changed = before.map(|byte| !byte);

    // The backend refuses on its own, without the checks above it.
    let error = memory.write(start, &changed).unwrap_err();
    assert!(matches!(error, Error::Unwritable { .. }), "{error:?}");
    let error = write(memory.as_ref(), start, &changed, &WriteOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Unwritable { .. }), "{error:?}");

    let mut after = [0; 4];
    memory.read(start, &mut after).unwrap();
    assert_eq!(after, before);
    let same = memory.regions().unwrap();
    let same = same.iter().find(|region| region.range.contains(start));
    assert_eq!(same.unwrap().permissions, code.permissions);
}

#[test]
fn unmapped_memory_and_exited_processes_are_reported() {
    let mut fixture = Fixture::start();
    let memory = native().attach_writable(fixture.pid()).unwrap();
    let error = memory.write(MemoryAddress::new(0), &[0; 8]).unwrap_err();
    assert!(matches!(error, Error::Unwritable { .. }), "{error:?}");
    assert_eq!(memory.write(fixture.buffer, &[]).unwrap(), 0);
    fixture.stop();
    let error = memory.write(fixture.buffer, &[0; 8]).unwrap_err();
    assert!(matches!(error, Error::ProcessExited(_)), "{error:?}");
}

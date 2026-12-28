//! Tests the scanner through the backend of the current operating system.

#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

mod common;

use common::Fixture;
use memforge_core::{Error, MemoryRegion, ProcessMemory};
use memforge_integration_tests::BUFFER_LEN;
use memforge_scanner::{
    Comparison, MemoryDataType, Pattern, ScanControl, ScanOptions, ScanQuery, ScanSession, Value,
    find_patterns,
};

const MARKER: i32 = 0x5EC2_E7A9;

/// All writable memory of the fixture, which includes the buffer.
fn writable(memory: &dyn ProcessMemory) -> Vec<MemoryRegion> {
    let mut regions = memory.regions().unwrap();
    regions.retain(|region| region.permissions.write);
    regions
}

/// Only the region with the buffer.
fn around_buffer(fixture: &Fixture, memory: &dyn ProcessMemory) -> Vec<MemoryRegion> {
    let mut regions = memory.regions().unwrap();
    regions.retain(|region| region.range.contains(fixture.buffer));
    regions
}

fn start(
    memory: &dyn ProcessMemory,
    regions: &[MemoryRegion],
    comparison: Comparison,
) -> ScanSession {
    ScanSession::start(
        memory,
        regions,
        &ScanQuery::new(MemoryDataType::I32, comparison),
        &ScanOptions::default(),
        &mut ScanControl::default(),
    )
    .unwrap()
}

fn next(session: &mut ScanSession, memory: &dyn ProcessMemory, comparison: Comparison) {
    session
        .next(memory, &comparison, &mut ScanControl::default())
        .unwrap();
}

/// Offsets of the results that lie in the buffer.
fn offsets(session: &ScanSession, fixture: &Fixture) -> Vec<u64> {
    session
        .results()
        .filter_map(|result| result.address.offset_from(fixture.buffer))
        .filter(|offset| *offset < BUFFER_LEN as u64)
        .collect()
}

#[test]
fn a_known_value_is_found_and_followed() {
    let mut fixture = Fixture::start();
    fixture.write(2000, &MARKER.to_ne_bytes());
    fixture.write(3000, &MARKER.to_ne_bytes());
    let memory = fixture.attach();
    let memory = memory.as_ref();

    let exact = Comparison::Exact(Value::I32(MARKER));
    let mut session = start(memory, &writable(memory), exact);
    assert_eq!(offsets(&session, &fixture), [2000, 3000]);

    fixture.write(3000, &(MARKER + 1).to_ne_bytes());
    next(&mut session, memory, Comparison::Increased);
    assert_eq!(offsets(&session, &fixture), [3000]);
    let values: Vec<Value> = session.results().map(|result| result.value).collect();
    assert_eq!(values, [Value::I32(MARKER + 1)]);
}

#[test]
fn an_unknown_value_is_found_by_its_changes() {
    let mut fixture = Fixture::start();
    let memory = fixture.attach();
    let memory = memory.as_ref();
    let regions = around_buffer(&fixture, memory);

    let mut session = start(memory, &regions, Comparison::Unknown);
    assert_eq!(offsets(&session, &fixture).len(), BUFFER_LEN / 4);
    fixture.write(5000, &1i32.to_ne_bytes());
    next(&mut session, memory, Comparison::Changed);
    assert_eq!(offsets(&session, &fixture), [5000]);
    next(&mut session, memory, Comparison::Unchanged);
    assert_eq!(offsets(&session, &fixture), [5000]);
}

#[test]
fn a_pattern_is_found_in_the_whole_process() {
    let mut fixture = Fixture::start();
    fixture.write(4094, &[0xDE, 0xAD, 0x12, 0xEF]);
    let memory = fixture.attach();
    let memory = memory.as_ref();
    let regions = memory.regions().unwrap();
    let patterns: [Pattern; 2] = [
        "DE AD ?? EF".parse().unwrap(),
        "DE AD 1? EF".parse().unwrap(),
    ];
    let scan = find_patterns(
        memory,
        &regions,
        &patterns,
        &ScanOptions::default(),
        &mut ScanControl::default(),
    )
    .unwrap();

    let address = fixture.buffer.checked_add(4094).unwrap();
    let region = regions
        .iter()
        .find(|region| region.range.contains(address))
        .unwrap();
    let found: Vec<_> = scan
        .matches
        .iter()
        .filter(|found| found.address == address)
        .collect();
    assert_eq!(found.len(), 2);
    for found in found {
        assert_eq!(
            Some(found.region_offset),
            address.offset_from(region.range.start())
        );
    }
}

#[test]
fn an_exit_between_two_scans_is_reported() {
    let mut fixture = Fixture::start();
    let memory = fixture.attach();
    let memory = memory.as_ref();
    let regions = around_buffer(&fixture, memory);
    let mut session = start(memory, &regions, Comparison::Unknown);
    let count = session.count();
    fixture.stop();
    let error = session
        .next(memory, &Comparison::Changed, &mut ScanControl::default())
        .unwrap_err();
    assert!(matches!(error, Error::ProcessExited(_)), "{error:?}");
    assert_eq!(session.count(), count);
}

//! Tests snapshots through the backend of the current operating system.

#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

mod common;

use std::path::Path;

use common::Fixture;
use memforge_core::{AddressRange, Control, IdentityMatch, ProcessMemory};
use memforge_integration_tests::BUFFER_LEN;
use memforge_snapshot::{
    CaptureOptions, CompareOptions, capture, compare, open_snapshot, write_private_file,
};

fn take(memory: &dyn ProcessMemory, fixture: &Fixture, path: &Path) {
    let mut regions = memory.regions().unwrap();
    regions.retain(|region| region.range.contains(fixture.buffer));
    let options = CaptureOptions::default();
    write_private_file(path, false, |out| {
        capture(memory, &regions, &options, out, &mut Control::default())
    })
    .unwrap();
}

#[test]
fn a_change_between_two_snapshots_is_found() {
    let mut fixture = Fixture::start();
    let memory = fixture.attach();
    let folder = tempfile::tempdir().unwrap();
    let (before, after) = (folder.path().join("a"), folder.path().join("b"));
    take(memory.as_ref(), &fixture, &before);
    // 1000 % 251 is 247, so all three bytes are new.
    fixture.write(1000, &[1, 2, 3]);
    take(memory.as_ref(), &fixture, &after);

    let options = CompareOptions {
        range: Some(AddressRange::new(fixture.buffer, BUFFER_LEN as u64).unwrap()),
        ..CompareOptions::default()
    };
    let result = compare(
        open_snapshot(&before).unwrap(),
        open_snapshot(&after).unwrap(),
        &options,
        &mut Control::default(),
    )
    .unwrap();
    assert_eq!(result.process, IdentityMatch::Same);
    assert_eq!(result.bytes_compared, BUFFER_LEN as u64);
    assert_eq!(result.bytes_changed, 3);
    let change = &result.changes[0];
    assert_eq!(change.range.start().offset_from(fixture.buffer), Some(1000));
    assert_eq!(change.old, [247, 248, 249]);
    assert_eq!(change.new, [1, 2, 3]);
}

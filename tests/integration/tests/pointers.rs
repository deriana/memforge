//! Finds pointer paths in the fixture and follows them in another run of it.

#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

mod common;

use common::Fixture;
use memforge_core::{Control, MemoryAddress, ProcessMemory};
use memforge_pointer::{Layout, PointerPath, PointerScanOptions, Resolution, check, scan, targets};
use memforge_snapshot::{CaptureOptions, SnapshotMemory, SnapshotReader, capture};

/// Where in the buffer the value of interest is.
const OFFSET: u64 = 0x40;

fn target(fixture: &Fixture) -> MemoryAddress {
    fixture.buffer.checked_add(OFFSET).unwrap()
}

fn find(memory: &dyn ProcessMemory, layout: &Layout, target: MemoryAddress) -> Vec<PointerPath> {
    let mut regions = memory.regions().unwrap();
    regions.retain(|region| region.permissions.write);
    let options = PointerScanOptions {
        max_depth: 2,
        max_offset: 0x100,
        ..PointerScanOptions::default()
    };
    let control = &mut Control::default();
    let found = scan(memory, layout, &regions, target, &options, control).unwrap();
    assert!(!found.truncated);
    found.paths
}

fn follow(memory: &dyn ProcessMemory, layout: &Layout, paths: &[PointerPath]) -> Vec<Resolution> {
    check(memory, layout, paths, &mut Control::default()).unwrap()
}

#[test]
fn a_path_leads_to_the_value_in_another_run() {
    let first = Fixture::start();
    let memory = first.attach();
    let layout = Layout::new(memory.as_ref()).unwrap();
    let paths = find(memory.as_ref(), &layout, target(&first));
    // From the variable over the object on the heap.
    let expected = |path: &&PointerPath| {
        path.base.to_string().contains("fixture") && path.offsets.last() == Some(&(OFFSET as i64))
    };
    let path = paths.iter().find(expected).expect("the path is missing");
    assert_eq!(path.depth(), 2);

    let second = Fixture::start();
    let memory = second.attach();
    let layout = Layout::new(memory.as_ref()).unwrap();
    let resolutions = follow(memory.as_ref(), &layout, std::slice::from_ref(path));
    let resolution = &resolutions[0];
    assert_eq!(resolution.target(), Some(target(&second)), "{resolution:?}");
    let mut byte = [0];
    memory.read(target(&second), &mut byte).unwrap();
    assert_eq!(u64::from(byte[0]), OFFSET);
}

#[test]
fn paths_are_compared_across_snapshots() {
    let take = |fixture: &Fixture| {
        let memory = fixture.attach();
        let regions = memory.regions().unwrap();
        let mut file = Vec::new();
        let options = CaptureOptions::default();
        let control = &mut Control::default();
        capture(memory.as_ref(), &regions, &options, &mut file, control).unwrap();
        let reader = SnapshotReader::new(file.as_slice()).unwrap();
        SnapshotMemory::load(reader, u64::MAX, &mut Control::default()).unwrap()
    };
    let (first, second) = (Fixture::start(), Fixture::start());
    let (old, new) = (take(&first), take(&second));
    let layout = Layout::of_part(&old).unwrap();
    let paths = find(&old, &layout, target(&first));
    let resolutions = follow(&new, &Layout::of_part(&new).unwrap(), &paths);
    // Others only worked by chance and may lead elsewhere now.
    let mut found = targets(&resolutions).into_iter();
    assert!(found.any(|(address, _)| address == target(&second)));
}

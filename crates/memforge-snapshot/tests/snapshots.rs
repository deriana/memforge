//! Snapshots of an in-memory process.

#[path = "../../memforge-scanner/tests/common/mod.rs"]
mod common;

use common::FakeProcess;
use memforge_core::{
    AddressRange, CancellationToken, Control, Error, IdentityMatch, MemoryAddress, ProcessMemory,
    Result,
};
use memforge_snapshot::{
    CaptureOptions, CompareOptions, FORMAT_VERSION, SnapshotComparison, SnapshotInfo,
    SnapshotMemory, SnapshotReader, capture, compare, extract, write_private_file,
};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

fn range(start: u64, size: u64) -> AddressRange {
    AddressRange::new(MemoryAddress::new(start), size).unwrap()
}

fn take_with(memory: &FakeProcess, compress: bool) -> Vec<u8> {
    let options = CaptureOptions {
        compress,
        ..CaptureOptions::default()
    };
    let mut file = Vec::new();
    let regions = memory.regions().unwrap();
    capture(
        memory,
        &regions,
        &options,
        &mut file,
        &mut Control::default(),
    )
    .unwrap();
    file
}

fn take(memory: &FakeProcess) -> Vec<u8> {
    take_with(memory, true)
}

fn verify(file: &[u8]) -> Result<SnapshotInfo> {
    SnapshotReader::new(file)?.verify(&mut Control::default())
}

fn diff_with(old: &[u8], new: &[u8], options: &CompareOptions) -> Result<SnapshotComparison> {
    compare(
        SnapshotReader::new(old)?,
        SnapshotReader::new(new)?,
        options,
        &mut Control::default(),
    )
}

fn diff(old: &[u8], new: &[u8]) -> SnapshotComparison {
    diff_with(old, new, &CompareOptions::default()).unwrap()
}

/// The bytes of a snapshot by address.
fn contents(file: &[u8]) -> Vec<(u64, u8)> {
    let mut reader = SnapshotReader::new(file).unwrap();
    let mut bytes = Vec::new();
    while let Some(chunk) = reader.next_chunk().unwrap() {
        bytes.extend((chunk.address.get()..).zip(chunk.data.iter().copied()));
    }
    bytes
}

/// Something between constant and random, longer than one chunk.
fn varied(len: usize) -> Vec<u8> {
    (0..len as u32)
        .map(|index| (index.wrapping_mul(2_654_435_761) >> (index >> 12 & 31)) as u8)
        .collect()
}

#[test]
fn a_snapshot_is_read_like_a_process() {
    let data = varied(0x3_0000);
    let memory = FakeProcess::new()
        .map(0x1000, data.clone())
        .map(0x8_0000, vec![7; 0x1000]);
    let file = take(&memory);
    let load = |max_bytes| {
        let reader = SnapshotReader::new(file.as_slice())?;
        SnapshotMemory::load(reader, max_bytes, &mut Control::default())
    };
    let loaded = load(0x3_1000).unwrap();
    assert_eq!(loaded.regions().unwrap(), memory.regions().unwrap());
    assert_eq!(loaded.process().pid, memory.process().pid);
    let read = |address: u64, len: usize| {
        let mut buffer = vec![0; len];
        let count = loaded.read(MemoryAddress::new(address), &mut buffer)?;
        buffer.truncate(count);
        Ok::<_, Error>(buffer)
    };
    // Across the pieces of the file, and up to the end of the mapping.
    assert_eq!(read(0x1001, 0x2_0000).unwrap(), data[1..0x2_0001]);
    assert_eq!(read(0x3_0ffe, 10).unwrap(), data[0x2_fffe..]);
    assert_eq!(read(0x8_0fff, 2).unwrap(), [7]);
    for address in [0, 0xfff, 0x3_1000, 0x8_1000] {
        assert!(matches!(read(address, 1), Err(Error::Unreadable(_))));
    }
    assert!(matches!(load(0x3_0fff), Err(Error::LimitExceeded(_))));
}

#[test]
fn contents_and_metadata_survive() {
    let data = varied(0x9_0001);
    let memory = FakeProcess::new()
        .map(0x1000, data.clone())
        .map(0x100_0000, vec![0; 0x3000]);
    for compress in [false, true] {
        let file = take_with(&memory, compress);
        let info = verify(&file).unwrap();
        assert_eq!(info.captured_bytes, data.len() as u64 + 0x3000);
        assert_eq!(info.metadata.format_version, FORMAT_VERSION);
        assert_eq!(
            info.metadata.process.identity(),
            memory.process().identity()
        );
        assert_eq!(info.metadata.operating_system, std::env::consts::OS);
        assert_eq!(info.metadata.captured_regions, memory.regions().unwrap());
        assert!(info.metadata.timestamp > 1_700_000_000);
        let expected: Vec<(u64, u8)> = (0x1000..)
            .zip(data.iter().copied())
            .chain((0x100_0000..0x100_3000).map(|address| (address, 0)))
            .collect();
        assert_eq!(contents(&file), expected);
    }
    assert!(take_with(&memory, true).len() < take_with(&memory, false).len());
}

#[test]
fn memory_that_disappears_is_left_out() {
    let memory = FakeProcess::new()
        .map(0x1000, vec![1; 0x1000])
        .map(0x3000, vec![2; 0x1000]);
    let regions = memory.regions().unwrap();
    memory.unmap(0x1000);
    let mut file = Vec::new();
    let options = CaptureOptions::default();
    let summary = capture(
        &memory,
        &regions,
        &options,
        &mut file,
        &mut Control::default(),
    )
    .unwrap();
    assert_eq!(summary.bytes_unreadable, 0x1000);
    assert_eq!(summary.info, verify(&file).unwrap());
    assert_eq!(contents(&file)[0], (0x3000, 2));
}

#[test]
fn limits_exits_and_cancellation_stop_a_capture() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    let regions = memory.regions().unwrap();
    let run = |options: &CaptureOptions, control: &mut Control| {
        capture(&memory, &regions, options, std::io::sink(), control).unwrap_err()
    };
    let small = CaptureOptions {
        max_bytes: 0xfff,
        ..CaptureOptions::default()
    };
    assert!(matches!(
        run(&small, &mut Control::default()),
        Error::LimitExceeded(_)
    ));
    let token = CancellationToken::new();
    token.cancel();
    let options = CaptureOptions::default();
    assert!(matches!(
        run(&options, &mut Control::new(token)),
        Error::Cancelled
    ));
    memory.exit();
    assert!(matches!(
        run(&options, &mut Control::default()),
        Error::ProcessExited(_)
    ));
}

#[test]
fn changes_are_found_as_runs() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x10_0000]);
    let before = take(&memory);
    memory.write(0x1010, &[1, 2, 3]);
    // Across the border of two pieces and of two chunks.
    memory.write(0x1ffe, &[9; 4]);
    memory.write(0x4_0ff0, &[7; 0x40]);
    let result = diff(&before, &take(&memory));
    let runs: Vec<_> = result.changes.iter().map(|change| change.range).collect();
    assert_eq!(
        runs,
        [range(0x1010, 3), range(0x1ffe, 4), range(0x4_0ff0, 0x40)]
    );
    assert_eq!(result.changes[0].old, [0, 0, 0]);
    assert_eq!(result.changes[0].new, [1, 2, 3]);
    assert_eq!(result.changes[2].new, [7; 32]);
    assert_eq!(result.change_count, 3);
    assert_eq!(result.bytes_changed, 3 + 4 + 0x40);
    assert_eq!(result.bytes_compared, 0x10_0000);
    assert_eq!(result.process, IdentityMatch::Same);
    assert!(result.regions.is_empty());
}

#[test]
fn a_comparison_can_be_limited() {
    let memory = FakeProcess::new()
        .map(0x1000, vec![0; 0x1000])
        .map(0x5000, vec![0; 0x1000]);
    let before = take(&memory);
    for address in [0x1000, 0x1800, 0x1900, 0x5000] {
        memory.write(address, &[1]);
    }
    let options = CompareOptions {
        range: Some(range(0x1800, 0x800)),
        max_changes: 1,
    };
    let result = diff_with(&before, &take(&memory), &options).unwrap();
    assert_eq!(result.bytes_compared, 0x800);
    assert_eq!(result.change_count, 2);
    assert_eq!(result.changes.len(), 1);
    assert_eq!(result.changes[0].range, range(0x1800, 1));
}

#[test]
fn mappings_that_came_and_went_are_reported() {
    let before = take(
        &FakeProcess::new()
            .map(0x1000, vec![1; 0x1000])
            .map(0x5000, vec![1; 0x1000]),
    );
    let after = take(
        &FakeProcess::with_start_time(2)
            .map(0x1800, vec![1; 0x1000])
            .map(0x5000, vec![2; 0x10]),
    );
    let result = diff(&before, &after);
    assert_eq!(result.process, IdentityMatch::Different);
    assert_eq!(result.bytes_compared, 0x800 + 0x10);
    assert_eq!(result.bytes_only_in_old, 0x800 + 0xff0);
    assert_eq!(result.bytes_only_in_new, 0x800);
    assert_eq!(result.regions.removed[0].range, range(0x1000, 0x1000));
    assert_eq!(result.regions.added[0].range, range(0x1800, 0x1000));
    assert_eq!(result.regions.altered.len(), 1);
}

#[test]
fn a_range_can_be_extracted_if_it_is_complete() {
    let data = varied(0x9_0000);
    let file = take(&FakeProcess::new().map(0x1000, data.clone()));
    let run = |range| {
        let mut out = Vec::new();
        let reader = SnapshotReader::new(file.as_slice()).unwrap();
        extract(reader, range, &mut out, &mut Control::default()).map(|_| out)
    };
    assert_eq!(
        run(range(0x4_0f00, 0x200)).unwrap(),
        data[0x3_ff00..0x4_0100]
    );
    assert!(run(range(0xfff, 2)).is_err());
    assert!(run(range(0x9_0fff, 2)).is_err());
}

#[test]
fn files_are_only_created_on_success() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.mfsnap");
    let entries = || std::fs::read_dir(folder.path()).unwrap().count();
    let failed: Result<()> = write_private_file(&path, false, |out| {
        out.write_all(b"secret").unwrap();
        Err(Error::Cancelled)
    });
    assert!(failed.is_err());
    assert_eq!(entries(), 0);

    let write = |overwrite, text: &'static [u8]| {
        write_private_file(&path, overwrite, |out| {
            out.write_all(text).unwrap();
            Ok(())
        })
    };
    write(false, b"one").unwrap();
    assert!(write(false, b"two").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"one");
    write(true, b"two").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"two");
    assert_eq!(entries(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

/// A version 1 file built by hand from `docs/snapshot-format.md`. It has one
/// region at 0x1000 with four bytes and then `chunks`.
fn by_hand(version: u32, chunks: &[u8]) -> Vec<u8> {
    let mut metadata = Vec::new();
    metadata.extend(1_800_000_000u64.to_le_bytes());
    metadata.extend(42u32.to_le_bytes());
    metadata.extend(3u32.to_le_bytes());
    metadata.extend(b"app");
    metadata.push(0); // no path
    metadata.push(2); // x86_64
    metadata.push(1); // a start time follows
    metadata.extend(99u64.to_le_bytes());
    metadata.extend(5u32.to_le_bytes());
    metadata.extend(b"linux");
    metadata.push(0); // little-endian
    metadata.extend(1u64.to_le_bytes()); // regions
    metadata.extend(0x1000u64.to_le_bytes());
    metadata.extend(4u64.to_le_bytes());
    metadata.extend([0, 1, 0b01_0011]); // committed, anonymous, rw private
    metadata.push(0); // no backing file
    metadata.push(1); // a label follows
    metadata.extend(6u32.to_le_bytes());
    metadata.extend(b"[heap]");

    let mut file = b"MFSNAP\r\n".to_vec();
    file.extend(version.to_le_bytes());
    file.extend((metadata.len() as u32).to_le_bytes());
    file.extend(metadata);
    file.extend(chunks);
    file.push(0);
    let hash = Sha256::digest(&file);
    file.extend(hash);
    file
}

fn chunk(tag: u8, address: u64, len: u32, stored: u32, data: &[u8]) -> Vec<u8> {
    let mut chunk = vec![tag];
    chunk.extend(address.to_le_bytes());
    chunk.extend(len.to_le_bytes());
    chunk.extend(stored.to_le_bytes());
    chunk.extend(data);
    chunk
}

#[test]
fn version_1_stays_readable() {
    let file = by_hand(1, &chunk(1, 0x1000, 4, 4, &[1, 2, 3, 4]));
    let info = verify(&file).unwrap();
    let process = &info.metadata.process;
    assert_eq!((process.pid.get(), process.name.as_str()), (42, "app"));
    assert_eq!(process.start_time, Some(99));
    let region = &info.metadata.captured_regions[0];
    assert_eq!(region.name(), Some("[heap]"));
    assert_eq!(region.shared, Some(false));
    assert_eq!(region.permissions.to_string(), "rw-");
    assert_eq!(contents(&file)[3], (0x1003, 4));

    let error = verify(&by_hand(2, &[])).unwrap_err().to_string();
    assert!(error.contains("version 2"), "{error}");
}

/// These files have a correct hash, as a hostile one would.
#[test]
fn hostile_files_are_rejected() {
    let valid = chunk(1, 0x1000, 2, 2, &[1, 2]);
    let twice = [valid.clone(), valid].concat();
    for (name, chunks) in [
        ("repeated", twice),
        ("outside the region", chunk(1, 0x1003, 2, 2, &[1, 2])),
        ("before the region", chunk(1, 0, 1, 1, &[1])),
        ("huge", chunk(1, 0x1000, u32::MAX, u32::MAX, &[])),
        ("huge when packed", chunk(2, 0x1000, 4, u32::MAX, &[])),
        ("empty", chunk(1, 0x1000, 0, 0, &[])),
        ("not lz4", chunk(2, 0x1000, 4, 2, &[0xff, 0xff])),
        ("wrong length", chunk(2, 0x1000, 4, 2, &[0x10, 7])),
        ("unknown tag", chunk(9, 0x1000, 1, 1, &[1])),
        ("end of address space", chunk(1, u64::MAX, 2, 2, &[1, 2])),
    ] {
        let result = verify(&by_hand(1, &chunks));
        assert!(matches!(result, Err(Error::InvalidFile(_))), "{name}");
    }
    let mut trailing = by_hand(1, &[]);
    trailing.push(0);
    assert!(verify(&trailing).is_err());
}

#[test]
fn every_truncation_is_detected() {
    let file = take(&FakeProcess::new().map(0x1000, varied(300)));
    for len in 0..file.len() {
        assert!(verify(&file[..len]).is_err(), "length {len}");
    }
}

proptest! {
    #[test]
    fn every_changed_byte_is_detected(position in any::<prop::sample::Index>(), flip in 1u8..) {
        let mut file = take(&FakeProcess::new().map(0x1000, varied(3000)));
        let position = position.index(file.len());
        file[position] ^= flip;
        prop_assert!(matches!(verify(&file), Err(Error::InvalidFile(_))));
    }

    #[test]
    fn comparisons_agree_with_testing_every_byte(
        old in prop::collection::vec(0u8..2, 1..600),
        new in prop::collection::vec(0u8..2, 1..600),
        shift in 0u64..700,
    ) {
        let start = 0x1000;
        let result = diff(
            &take(&FakeProcess::new().map(start, old.clone())),
            &take(&FakeProcess::new().map(start + shift, new.clone())),
        );
        let common: Vec<(u64, bool)> = (0..old.len() as u64)
            .filter_map(|offset| {
                let index = offset.checked_sub(shift)? as usize;
                new.get(index).map(|byte| (start + offset, *byte != old[offset as usize]))
            })
            .collect();
        prop_assert_eq!(result.bytes_compared, common.len() as u64);
        prop_assert_eq!(result.bytes_only_in_old, (old.len() - common.len()) as u64);
        prop_assert_eq!(result.bytes_only_in_new, (new.len() - common.len()) as u64);
        let expected: Vec<u64> =
            common.iter().filter(|(_, changed)| *changed).map(|(address, _)| *address).collect();
        let found: Vec<u64> = result
            .changes
            .iter()
            .flat_map(|change| change.range.start().get()..change.range.end().get())
            .collect();
        prop_assert_eq!(found, expected);
        // Runs never touch each other.
        let touching = result.changes.windows(2).any(|pair| pair[0].range.end() == pair[1].range.start());
        prop_assert!(!touching);
    }
}

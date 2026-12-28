//! Comparison of two snapshots.

use std::io::Read;

use memforge_core::{
    AddressRange, Control, IdentityMatch, MemoryAddress, MemoryRegion, RegionChanges, Result,
};

use crate::reader::{SnapshotInfo, SnapshotReader};

/// Bytes that a [`Change`] shows at most of either side.
const PREVIEW: usize = 32;

/// Unchanged memory is skipped in pieces of this size.
const PIECE: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareOptions {
    /// Compares only this part of the address space.
    pub range: Option<AddressRange>,
    /// Changes to describe. All of them are counted.
    pub max_changes: usize,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            range: None,
            max_changes: 10_000,
        }
    }
}

/// A run of consecutive bytes that all differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub range: AddressRange,
    /// The first bytes of the run as they were.
    pub old: Vec<u8>,
    /// The first bytes of the run as they are now.
    pub new: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotComparison {
    pub old: SnapshotInfo,
    pub new: SnapshotInfo,
    /// Whether both show the same run of a process.
    pub process: IdentityMatch,
    /// Bytes that are in both snapshots.
    pub bytes_compared: u64,
    pub bytes_changed: u64,
    pub bytes_only_in_old: u64,
    pub bytes_only_in_new: u64,
    pub change_count: u64,
    /// The first changes in ascending address order.
    pub changes: Vec<Change>,
    /// Differences between the captured regions.
    pub regions: RegionChanges,
}

impl SnapshotComparison {
    pub fn bytes_unchanged(&self) -> u64 {
        self.bytes_compared - self.bytes_changed
    }
}

/// One of the two snapshots and the part of its current chunk that is left.
struct Side<R> {
    reader: SnapshotReader<R>,
    range: Option<AddressRange>,
    address: MemoryAddress,
    data: Vec<u8>,
    position: usize,
}

impl<R: Read> Side<R> {
    fn new(reader: SnapshotReader<R>, range: Option<AddressRange>) -> Self {
        Self {
            reader,
            range,
            address: MemoryAddress::new(0),
            data: Vec::new(),
            position: 0,
        }
    }

    /// The memory that follows, or `None` at the end of the snapshot.
    fn peek(&mut self) -> Result<Option<(u64, &[u8])>> {
        while self.position == self.data.len() {
            let Some(chunk) = self.reader.next_chunk()? else {
                return Ok(None);
            };
            let whole = AddressRange::new(chunk.address, chunk.data.len() as u64)?;
            let selected = self
                .range
                .map_or(Some(whole), |range| whole.intersection(range));
            self.data.clear();
            self.position = 0;
            if let Some(part) = selected {
                let start = (part.start().get() - chunk.address.get()) as usize;
                self.address = part.start();
                self.data
                    .extend_from_slice(&chunk.data[start..start + part.size() as usize]);
            }
        }
        Ok(Some((
            self.address.get() + self.position as u64,
            &self.data[self.position..],
        )))
    }

    /// Moves on by `len` bytes, or to the end of the chunk if it is closer.
    fn skip(&mut self, len: u64) -> u64 {
        let left = self.data.len() - self.position;
        let len = usize::try_from(len).map_or(left, |len| len.min(left));
        self.position += len;
        len as u64
    }
}

/// Finds the differences from `old` to `new` and verifies both snapshots.
pub fn compare<A: Read, B: Read>(
    old: SnapshotReader<A>,
    new: SnapshotReader<B>,
    options: &CompareOptions,
    control: &mut Control,
) -> Result<SnapshotComparison> {
    let regions = RegionChanges::between(
        &selected_regions(&old, options.range),
        &selected_regions(&new, options.range),
    );
    let process = old
        .metadata()
        .process
        .identity()
        .compare(&new.metadata().process.identity());
    let (mut old, mut new) = (Side::new(old, options.range), Side::new(new, options.range));
    let mut changes = Changes::new(options.max_changes);
    let (mut compared, mut only_in_old, mut only_in_new) = (0, 0, 0);
    loop {
        control.cancellation().check()?;
        let skipped = match (old.peek()?, new.peek()?) {
            (None, None) => break,
            (Some(_), None) => (old.skip(u64::MAX), 0),
            (None, Some(_)) => (0, new.skip(u64::MAX)),
            (Some((a, _)), Some((b, _))) if a < b => (old.skip(b - a), 0),
            (Some((a, _)), Some((b, _))) if b < a => (0, new.skip(a - b)),
            (Some((address, before)), Some((_, after))) => {
                let len = before.len().min(after.len());
                changes.compare(address, &before[..len], &after[..len]);
                compared += old.skip(len as u64);
                new.skip(len as u64);
                control.report(old.reader.progress(changes.count));
                (0, 0)
            }
        };
        only_in_old += skipped.0;
        only_in_new += skipped.1;
    }
    let changes = changes.finish();
    Ok(SnapshotComparison {
        old: old.reader.into_info()?,
        new: new.reader.into_info()?,
        process,
        bytes_compared: compared,
        bytes_changed: changes.bytes,
        bytes_only_in_old: only_in_old,
        bytes_only_in_new: only_in_new,
        change_count: changes.count,
        changes: changes.list,
        regions,
    })
}

fn selected_regions<R: Read>(
    snapshot: &SnapshotReader<R>,
    range: Option<AddressRange>,
) -> Vec<MemoryRegion> {
    let mut regions = snapshot.metadata().captured_regions.clone();
    regions.retain(|region| range.is_none_or(|range| region.range.intersection(range).is_some()));
    regions
}

/// A run that may still grow.
struct Run {
    start: u64,
    len: u64,
    old: Vec<u8>,
    new: Vec<u8>,
}

struct Changes {
    max: usize,
    list: Vec<Change>,
    count: u64,
    bytes: u64,
    run: Option<Run>,
}

impl Changes {
    fn new(max: usize) -> Self {
        Self {
            max,
            list: Vec::new(),
            count: 0,
            bytes: 0,
            run: None,
        }
    }

    fn compare(&mut self, address: u64, old: &[u8], new: &[u8]) {
        for (index, (old, new)) in old.chunks(PIECE).zip(new.chunks(PIECE)).enumerate() {
            // Most memory is unchanged, and comparing slices is much faster.
            if old == new {
                continue;
            }
            let address = address + (index * PIECE) as u64;
            let mut position = 0;
            while position < old.len() {
                let differs = |(a, b): (&u8, &u8)| a != b;
                let rest = || old[position..].iter().zip(&new[position..]);
                let Some(gap) = rest().position(differs) else {
                    break;
                };
                let start = position + gap;
                let len = old[start..]
                    .iter()
                    .zip(&new[start..])
                    .position(|pair| !differs(pair))
                    .unwrap_or(old.len() - start);
                self.add(
                    address + start as u64,
                    &old[start..start + len],
                    &new[start..start + len],
                );
                position = start + len;
            }
        }
    }

    /// Adds a run, joining it with the one before if they touch.
    fn add(&mut self, start: u64, old: &[u8], new: &[u8]) {
        self.bytes += old.len() as u64;
        let extends = |run: &&mut Run| run.start + run.len == start;
        if let Some(run) = self.run.as_mut().filter(extends) {
            let room = PREVIEW.saturating_sub(run.old.len()).min(old.len());
            run.old.extend_from_slice(&old[..room]);
            run.new.extend_from_slice(&new[..room]);
            run.len += old.len() as u64;
            return;
        }
        self.store_run();
        self.count += 1;
        let shown = old.len().min(PREVIEW);
        self.run = Some(Run {
            start,
            len: old.len() as u64,
            old: old[..shown].to_vec(),
            new: new[..shown].to_vec(),
        });
    }

    fn store_run(&mut self) {
        if let Some(run) = self.run.take()
            && self.list.len() < self.max
            // The bytes were part of a valid range, so this never fails.
            && let Ok(range) = AddressRange::new(MemoryAddress::new(run.start), run.len)
        {
            self.list.push(Change {
                range,
                old: run.old,
                new: run.new,
            });
        }
    }

    fn finish(mut self) -> Self {
        self.store_run();
        self
    }
}

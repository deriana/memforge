//! Parallel traversal of address ranges.

use std::ops::Range;
use std::time::Duration;

use memforge_core::{AddressRange, Error, MemoryAddress, ProcessMemory, Result};
use rayon::prelude::*;

use crate::control::{ScanControl, ScanProgress};
use crate::reader::read_with_holes;

/// Limits of a scan. The defaults suit interactive use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanOptions {
    /// Memory read at once by each thread. The default was the fastest in the
    /// benchmark recorded in ADR 0005.
    pub chunk_size: usize,
    /// The scan stops once this many matches were found.
    pub max_matches: usize,
    /// Most memory that a scan for an unknown value may copy. The next scan
    /// briefly needs twice as much, to hold the old and the new values.
    pub max_unknown_bytes: u64,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            chunk_size: 64 * 1024,
            max_matches: 10_000_000,
            max_unknown_bytes: 1 << 30,
        }
    }
}

impl ScanOptions {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.chunk_size == 0 {
            return Err(Error::InvalidInput(
                "the chunk size must be at least 1".into(),
            ));
        }
        Ok(())
    }
}

/// What a scan did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanStatistics {
    pub bytes_read: u64,
    /// Memory in the scanned regions that could not be read.
    pub bytes_unreadable: u64,
    pub duration: Duration,
}

impl ScanStatistics {
    pub(crate) fn add(&mut self, other: Self) {
        self.bytes_read += other.bytes_read;
        self.bytes_unreadable += other.bytes_unreadable;
    }

    /// Accounts for a read of `requested` bytes.
    pub(crate) fn record(&mut self, requested: usize, readable: &[Range<usize>]) {
        let read: usize = readable.iter().map(Range::len).sum();
        self.bytes_read += read as u64;
        self.bytes_unreadable += (requested - read) as u64;
    }
}

/// Collects what the threads found, in address order.
pub(crate) trait Collection: Send + Sized {
    fn count(&self) -> u64;

    fn append(&mut self, other: Self);

    fn truncate(&mut self, count: usize);
}

/// Buffers that are kept from one piece of work to the next.
#[derive(Default)]
pub(crate) struct Workspace {
    pub buffer: Vec<u8>,
    pub readable: Vec<Range<usize>>,
    pub found: Vec<usize>,
}

impl Workspace {
    /// Reads `len` bytes. Afterwards `readable` tells which parts of the start
    /// of `buffer` are valid.
    pub fn read(
        &mut self,
        memory: &dyn ProcessMemory,
        address: MemoryAddress,
        len: usize,
    ) -> Result<()> {
        if self.buffer.len() < len {
            self.buffer.resize(len, 0);
        }
        read_with_holes(memory, address, &mut self.buffer[..len], &mut self.readable)
    }
}

/// Runs `work` on batches of `items` in parallel and hands the results to
/// `finish` in order, until that returns `false`.
///
/// Only one batch is in flight, which bounds the memory in use. Cancellation is
/// checked before every item.
pub(crate) fn in_batches<I: Sync, R: Send>(
    items: impl Iterator<Item = I>,
    control: &mut ScanControl,
    work: impl Fn(&I, &mut Workspace) -> Result<R> + Sync,
    mut finish: impl FnMut(&mut ScanControl, Vec<R>) -> bool,
) -> Result<()> {
    let batch_size = rayon::current_num_threads() * 4;
    let mut workspaces: Vec<Workspace> = Vec::new();
    workspaces.resize_with(batch_size, Workspace::default);
    let mut items = items.fuse();
    loop {
        let cancellation = control.cancellation().clone();
        cancellation.check()?;
        let batch: Vec<I> = items.by_ref().take(batch_size).collect();
        if batch.is_empty() {
            return Ok(());
        }
        let results: Vec<R> = workspaces
            .par_iter_mut()
            .zip(&batch)
            .map(|(workspace, item)| {
                cancellation.check()?;
                work(item, workspace)
            })
            .collect::<Result<_>>()?;
        if !finish(control, results) {
            return Ok(());
        }
    }
}

/// A contiguous piece of memory that was read.
pub(crate) struct Segment<'a> {
    pub address: MemoryAddress,
    pub data: &'a [u8],
    /// Only values starting below this offset belong to the segment. The bytes
    /// after it are there to complete them and belong to the next chunk.
    pub limit: usize,
}

pub(crate) struct Outcome<C> {
    pub collection: C,
    pub statistics: ScanStatistics,
    pub truncated: bool,
}

/// Which memory to visit, and how.
pub(crate) struct Plan<'a> {
    pub ranges: &'a [AddressRange],
    /// One less than the size of the longest value, so that values across two
    /// chunks are seen exactly once.
    pub overlap: usize,
    pub chunk_size: usize,
    pub max_count: usize,
}

/// Visits all readable memory in the ranges of `plan`.
pub(crate) fn scan_ranges<C: Collection>(
    memory: &dyn ProcessMemory,
    plan: Plan,
    control: &mut ScanControl,
    empty: impl Fn() -> C + Sync,
    visit: impl Fn(Segment, &mut C, &mut Vec<usize>) + Sync,
) -> Result<Outcome<C>> {
    struct Chunk {
        address: MemoryAddress,
        len: usize,
        /// `len` plus the overlap, as far as the range allows.
        read_len: usize,
    }

    let Plan {
        ranges,
        overlap,
        chunk_size,
        max_count,
    } = plan;
    let chunks = ranges.iter().flat_map(|range| {
        let (start, size) = (range.start().get(), range.size());
        (0..size).step_by(chunk_size).map(move |offset| {
            let left = size - offset;
            let clamp = |len: usize| usize::try_from(left).map_or(len, |left| left.min(len));
            Chunk {
                address: MemoryAddress::new(start + offset),
                len: clamp(chunk_size),
                read_len: clamp(chunk_size.saturating_add(overlap)),
            }
        })
    });
    let total = ranges.iter().map(|range| range.size()).sum();
    let mut completed = 0;
    let mut outcome = Outcome {
        collection: empty(),
        statistics: ScanStatistics::default(),
        truncated: false,
    };
    in_batches(
        chunks,
        control,
        |chunk, workspace| {
            workspace.read(memory, chunk.address, chunk.read_len)?;
            let mut collection = empty();
            let mut statistics = ScanStatistics::default();
            for readable in &workspace.readable {
                // Beyond `len` the memory is counted with the next chunk.
                if readable.start >= chunk.len {
                    break;
                }
                let limit = readable.end.min(chunk.len) - readable.start;
                statistics.bytes_read += limit as u64;
                visit(
                    Segment {
                        address: MemoryAddress::new(chunk.address.get() + readable.start as u64),
                        data: &workspace.buffer[readable.clone()],
                        limit,
                    },
                    &mut collection,
                    &mut workspace.found,
                );
            }
            statistics.bytes_unreadable = chunk.len as u64 - statistics.bytes_read;
            Ok((collection, statistics, chunk.len as u64))
        },
        |control, results| {
            for (collection, statistics, len) in results {
                outcome.collection.append(collection);
                outcome.statistics.add(statistics);
                completed += len;
            }
            if outcome.collection.count() > max_count as u64 {
                outcome.collection.truncate(max_count);
                outcome.truncated = true;
            }
            control.report(ScanProgress {
                completed,
                total,
                matches: outcome.collection.count(),
            });
            !outcome.truncated
        },
    )?;
    Ok(outcome)
}

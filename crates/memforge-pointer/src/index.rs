//! A list of everything in memory that looks like a pointer.

use memforge_core::reading::{read_with_holes, readable_ranges};
use memforge_core::{Control, Error, MemoryAddress, MemoryRegion, ProcessMemory, Progress, Result};
use rayon::prelude::*;

use crate::layout::{Layout, decode};

/// The same as for value scans, see ADR 0005.
const CHUNK: u64 = 64 * 1024;

/// Sorted by value first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Pointer {
    pub value: u64,
    pub address: u64,
}

pub(crate) struct Index {
    pub pointers: Vec<Pointer>,
    pub bytes_read: u64,
}

impl Index {
    /// Collects the aligned values in `regions` that are addresses of readable
    /// memory.
    pub fn build(
        memory: &dyn ProcessMemory,
        layout: &Layout,
        regions: &[MemoryRegion],
        max_pointers: usize,
        control: &mut Control,
    ) -> Result<Self> {
        let width = layout.pointer_width().bytes();
        let ranges = readable_ranges(regions)?;
        let total = ranges.iter().map(|range| range.size()).sum();
        let mut chunks = ranges.iter().flat_map(|range| {
            let (start, size) = (range.start().get(), range.size());
            (0..size)
                .step_by(CHUNK as usize)
                .map(move |offset| (start + offset, (size - offset).min(CHUNK) as usize))
        });
        let batch_size = rayon::current_num_threads() * 4;
        let mut index = Self {
            pointers: Vec::new(),
            bytes_read: 0,
        };
        let mut completed = 0;
        loop {
            control.cancellation().check()?;
            let batch: Vec<(u64, usize)> = chunks.by_ref().take(batch_size).collect();
            if batch.is_empty() {
                break;
            }
            let found: Vec<(Vec<Pointer>, u64)> = batch
                .par_iter()
                .map_init(
                    || (vec![0; CHUNK as usize], Vec::new()),
                    |(buffer, readable), (start, len)| {
                        let buffer = &mut buffer[..*len];
                        read_with_holes(memory, MemoryAddress::new(*start), buffer, readable)?;
                        let mut pointers = Vec::new();
                        let mut bytes = 0;
                        for part in readable.iter() {
                            bytes += part.len() as u64;
                            let address = start + part.start as u64;
                            collect(layout, width, address, &buffer[part.clone()], &mut pointers);
                        }
                        Ok((pointers, bytes))
                    },
                )
                .collect::<Result<_>>()?;
            for (mut pointers, bytes) in found {
                index.pointers.append(&mut pointers);
                index.bytes_read += bytes;
            }
            if index.pointers.len() > max_pointers {
                return Err(Error::LimitExceeded(format!(
                    "the selected memory holds more than {max_pointers} pointers; select fewer \
                     regions or raise the limit"
                )));
            }
            completed += batch.iter().map(|(_, len)| *len as u64).sum::<u64>();
            control.report(Progress {
                completed,
                total,
                found: index.pointers.len() as u64,
            });
        }
        index.pointers.par_sort_unstable();
        Ok(index)
    }

    /// The pointers with a value from `first` to `last`.
    pub fn between(&self, first: u64, last: u64) -> std::ops::Range<usize> {
        let start = self.pointers.partition_point(|entry| entry.value < first);
        let len = self.pointers[start..].partition_point(|entry| entry.value <= last);
        start..start + len
    }
}

fn collect(layout: &Layout, width: usize, start: u64, data: &[u8], pointers: &mut Vec<Pointer>) {
    let skipped = (start.next_multiple_of(width as u64) - start) as usize;
    let Some(data) = data.get(skipped..) else {
        return;
    };
    let start = start + skipped as u64;
    // Most values lie in the same memory as the one before.
    let mut latest = None;
    for (address, bytes) in (start..).step_by(width).zip(data.chunks_exact(width)) {
        let value = decode(bytes);
        if value == 0 {
            continue;
        }
        let target = MemoryAddress::new(value);
        if latest.is_none_or(|range: memforge_core::AddressRange| !range.contains(target)) {
            let Some(range) = layout.readable_around(target) else {
                continue;
            };
            latest = Some(range);
        }
        pointers.push(Pointer { value, address });
    }
}

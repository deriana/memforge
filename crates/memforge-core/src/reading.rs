//! Reads that step over inaccessible memory.

use std::ops::Range;

use crate::address::{AddressRange, MemoryAddress};
use crate::error::{Error, Result};
use crate::platform::ProcessMemory;
use crate::region::MemoryRegion;

/// Memory protection never changes within a page of this size. Systems with
/// larger pages only cost a few extra attempts.
const PAGE: u64 = 4096;

/// Fills `buffer` from `address` as far as possible and stores which parts of
/// it are valid in `readable`.
///
/// Memory can disappear between listing regions and reading them, so holes are
/// expected. Errors other than unreadable memory, such as the process having
/// exited, are returned.
pub fn read_with_holes(
    memory: &dyn ProcessMemory,
    address: MemoryAddress,
    buffer: &mut [u8],
    readable: &mut Vec<Range<usize>>,
) -> Result<()> {
    readable.clear();
    let len = buffer.len();
    let mut offset = 0;
    while offset < len {
        let Some(current) = address.checked_add(offset as u64) else {
            break;
        };
        let count = match memory.read(current, &mut buffer[offset..]) {
            Ok(count) => count.min(len - offset),
            Err(Error::Unreadable(_)) => 0,
            Err(error) => return Err(error),
        };
        if count > 0 {
            readable.push(offset..offset + count);
            offset += count;
        }
        if offset < len {
            // The byte here cannot be read, and neither can the rest of its page.
            let position = address.get().wrapping_add(offset as u64);
            offset += (PAGE - position % PAGE) as usize;
        }
    }
    Ok(())
}

/// The readable regions as ranges, joining neighbours so that a value across
/// the border of two regions is still found.
pub fn readable_ranges(regions: &[MemoryRegion]) -> Result<Vec<AddressRange>> {
    let mut ranges: Vec<AddressRange> = regions
        .iter()
        .filter(|region| region.is_readable())
        .map(|region| region.range)
        .collect();
    if ranges.is_empty() {
        return Err(Error::InvalidInput(
            "none of the selected regions is readable".into(),
        ));
    }
    ranges.sort_unstable();
    let mut merged: Vec<AddressRange> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start() <= last.end() => {
                let end = last.end().max(range.end());
                // The end is not below the start, so the size is right.
                let size = end.get() - last.start().get();
                *last = AddressRange::new(last.start(), size)?;
            }
            _ => merged.push(range),
        }
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::MemoryPermissions;

    fn region(start: u64, permissions: MemoryPermissions) -> MemoryRegion {
        let range = AddressRange::new(MemoryAddress::new(start), 0x1000).unwrap();
        MemoryRegion::new(range, permissions)
    }

    #[test]
    fn neighbours_are_joined_and_unreadable_regions_dropped() {
        let regions = [
            region(0x3000, MemoryPermissions::READ),
            region(0x1000, MemoryPermissions::READ_WRITE),
            region(0x2000, MemoryPermissions::READ),
            region(0x4000, MemoryPermissions::NONE),
            region(0x9000, MemoryPermissions::READ),
        ];
        let ranges: Vec<_> = readable_ranges(&regions)
            .unwrap()
            .into_iter()
            .map(|range| (range.start().get(), range.end().get()))
            .collect();
        assert_eq!(ranges, [(0x1000, 0x4000), (0x9000, 0xa000)]);
        assert!(readable_ranges(&regions[3..4]).is_err());
    }
}

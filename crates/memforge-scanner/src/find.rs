//! Search for byte patterns.

use std::time::Instant;

use memforge_core::{Error, MemoryAddress, MemoryRegion, ProcessMemory, Result};

use crate::control::ScanControl;
use crate::engine::{Collection, Plan, ScanOptions, ScanStatistics, scan_ranges};
use crate::pattern::Pattern;
use crate::reader::readable_ranges;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PatternMatch {
    pub address: MemoryAddress,
    /// Distance from the start of the region that contains the address.
    pub region_offset: u64,
    /// Index of the pattern in the list that was searched for.
    pub pattern: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternScan {
    /// Sorted by address, then by pattern.
    pub matches: Vec<PatternMatch>,
    /// Whether the search stopped at the match limit.
    pub truncated: bool,
    pub statistics: ScanStatistics,
}

impl Collection for Vec<PatternMatch> {
    fn count(&self) -> u64 {
        self.len() as u64
    }

    fn append(&mut self, mut other: Self) {
        Vec::append(self, &mut other);
    }

    fn truncate(&mut self, count: usize) {
        Vec::truncate(self, count);
    }
}

/// Finds every occurrence of any of `patterns` in the readable parts of
/// `regions`, passing over the memory once.
pub fn find_patterns(
    memory: &dyn ProcessMemory,
    regions: &[MemoryRegion],
    patterns: &[Pattern],
    options: &ScanOptions,
    control: &mut ScanControl,
) -> Result<PatternScan> {
    let started = Instant::now();
    options.validate()?;
    let longest = patterns
        .iter()
        .map(Pattern::len)
        .max()
        .ok_or_else(|| Error::InvalidInput("there is no pattern to search for".into()))?;
    let ranges = readable_ranges(regions)?;
    let outcome = scan_ranges(
        memory,
        Plan {
            ranges: &ranges,
            overlap: longest - 1,
            chunk_size: options.chunk_size,
            max_count: options.max_matches,
        },
        control,
        Vec::new,
        |segment, matches: &mut Vec<PatternMatch>, _| {
            let before = matches.len();
            for (index, pattern) in patterns.iter().enumerate() {
                // Only the overlap that this pattern needs, so that matches of
                // the next chunk are not found twice.
                let len = segment.data.len().min(segment.limit + pattern.len() - 1);
                pattern.find_in(&segment.data[..len], |offset| {
                    matches.push(PatternMatch {
                        address: MemoryAddress::new(segment.address.get() + offset as u64),
                        region_offset: 0,
                        pattern: index,
                    });
                });
            }
            if patterns.len() > 1 {
                matches[before..].sort_unstable();
            }
        },
    )?;

    let mut starts: Vec<MemoryAddress> = regions
        .iter()
        .filter(|region| region.is_readable())
        .map(|region| region.range.start())
        .collect();
    starts.sort_unstable();
    let mut matches = outcome.collection;
    for found in &mut matches {
        let next = starts.partition_point(|start| *start <= found.address);
        // Every match lies in a region, so there is always one before it.
        if let Some(offset) = next
            .checked_sub(1)
            .and_then(|index| found.address.offset_from(starts[index]))
        {
            found.region_offset = offset;
        }
    }
    Ok(PatternScan {
        matches,
        truncated: outcome.truncated,
        statistics: ScanStatistics {
            duration: started.elapsed(),
            ..outcome.statistics
        },
    })
}

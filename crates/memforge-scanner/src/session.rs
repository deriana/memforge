//! Typed scans over several stages.

use std::time::Instant;

use memforge_core::{
    Control, Error, IdentityMatch, MemoryAddress, MemoryRegion, ProcessIdentity, ProcessMemory,
    Progress, Result,
};

use crate::comparison::{Comparison, Matcher, compile};
use crate::engine::{Collection, Plan, ScanOptions, ScanStatistics, in_batches, scan_ranges};
use crate::results::{Candidates, Dense, DenseBlock, Sparse, aligned_offsets};
use memforge_core::reading::readable_ranges;
use memforge_core::{MemoryDataType, Value};

/// Listed candidates handled as one piece of work.
const CANDIDATES_PER_TASK: usize = 16 * 1024;

/// Candidates closer together than this are read with a single call.
const MAX_GAP: u64 = 4096;

/// Most memory that a single call reads for listed candidates. Every task keeps
/// a buffer of this size at most.
const MAX_SPAN: u64 = 256 * 1024;

/// What a first scan looks for.
#[derive(Debug, Clone, PartialEq)]
pub struct ScanQuery {
    pub data_type: MemoryDataType,
    pub comparison: Comparison,
    /// Only addresses divisible by this are considered. `None` stands for the
    /// size of the data type, or 1 for byte arrays.
    pub alignment: Option<u64>,
}

impl ScanQuery {
    pub fn new(data_type: MemoryDataType, comparison: Comparison) -> Self {
        Self {
            data_type,
            comparison,
            alignment: None,
        }
    }
}

/// An address whose value met every condition so far.
#[derive(Debug, Clone, PartialEq)]
pub struct ScanResult {
    pub address: MemoryAddress,
    /// The value seen by the latest scan.
    pub value: Value,
}

/// A search that is narrowed down scan by scan.
///
/// Each scan keeps the values it saw, and conditions such as
/// [`Comparison::Increased`] compare with those of the scan before.
#[derive(Debug, Clone)]
pub struct ScanSession {
    process: ProcessIdentity,
    data_type: MemoryDataType,
    width: usize,
    alignment: u64,
    stage: u32,
    truncated: bool,
    statistics: ScanStatistics,
    candidates: Candidates,
}

impl ScanSession {
    /// Runs the first scan over the readable parts of `regions`.
    pub fn start(
        memory: &dyn ProcessMemory,
        regions: &[MemoryRegion],
        query: &ScanQuery,
        options: &ScanOptions,
        control: &mut Control,
    ) -> Result<Self> {
        let started = Instant::now();
        options.validate()?;
        let comparison = &query.comparison;
        if comparison.needs_previous() {
            return Err(Error::InvalidInput(format!(
                "`{comparison}` compares with an earlier scan, so it cannot be the first"
            )));
        }
        let matcher = compile(query.data_type, comparison, None)?;
        let width = matcher.width();
        let alignment = query
            .alignment
            .unwrap_or(query.data_type.width().unwrap_or(1) as u64);
        if alignment == 0 {
            return Err(Error::InvalidInput(
                "the alignment must be at least 1".into(),
            ));
        }
        let ranges = readable_ranges(regions)?;
        let plan = Plan {
            ranges: &ranges,
            overlap: width - 1,
            chunk_size: options.chunk_size,
            max_count: options.max_matches,
        };

        let (candidates, mut statistics, truncated) = if *comparison == Comparison::Unknown {
            let total: u64 = ranges.iter().map(|range| range.size()).sum();
            if total > options.max_unknown_bytes {
                return Err(Error::LimitExceeded(format!(
                    "a scan for an unknown value would copy {total} bytes, but the limit is {}; \
                     select fewer regions or raise the limit",
                    options.max_unknown_bytes
                )));
            }
            let outcome = scan_ranges(
                memory,
                Plan {
                    max_count: usize::MAX,
                    ..plan
                },
                control,
                Dense::default,
                |segment, dense, _| {
                    if let Some(block) = DenseBlock::new(&segment, width, alignment) {
                        dense.push(block);
                    }
                },
            )?;
            let candidates = Candidates::Dense(outcome.collection);
            (candidates, outcome.statistics, outcome.truncated)
        } else {
            let outcome = scan_ranges(
                memory,
                plan,
                control,
                || Sparse::new(width),
                |segment, sparse, found| {
                    let offsets = aligned_offsets(segment.address, segment.limit, alignment);
                    let Some(offsets) = offsets else { return };
                    found.clear();
                    matcher.find(segment.data, None, offsets, found);
                    for &offset in found.iter() {
                        sparse.push(
                            MemoryAddress::new(segment.address.get() + offset as u64),
                            &segment.data[offset..offset + width],
                        );
                    }
                },
            )?;
            let candidates = Candidates::Sparse(outcome.collection);
            (candidates, outcome.statistics, outcome.truncated)
        };
        statistics.duration = started.elapsed();
        Ok(Self {
            process: memory.process().identity(),
            data_type: query.data_type,
            width,
            alignment,
            stage: 1,
            truncated,
            statistics,
            candidates,
        })
    }

    /// Keeps only the results that satisfy `comparison` now.
    ///
    /// If this fails or is cancelled, the session stays as it was.
    pub fn next(
        &mut self,
        memory: &dyn ProcessMemory,
        comparison: &Comparison,
        control: &mut Control,
    ) -> Result<()> {
        let started = Instant::now();
        if *comparison == Comparison::Unknown {
            return Err(Error::InvalidInput(
                "`unknown` keeps everything, so it is only useful as the first scan".into(),
            ));
        }
        self.check_process(memory)?;
        let matcher = compile(self.data_type, comparison, Some(self.width))?;
        let (candidates, mut statistics) = match &self.candidates {
            Candidates::Sparse(sparse) => {
                refine_sparse(memory, sparse, self.width, matcher.as_ref(), control)?
            }
            Candidates::Dense(dense) => self.refine_dense(memory, dense, &*matcher, control)?,
        };
        statistics.duration = started.elapsed();
        self.stage += 1;
        self.statistics = statistics;
        self.candidates = candidates;
        Ok(())
    }

    /// Fails if the results are not from the process behind `memory`.
    pub fn check_process(&self, memory: &dyn ProcessMemory) -> Result<()> {
        let attached = memory.process().identity();
        if self.process.compare(&attached) == IdentityMatch::Same {
            return Ok(());
        }
        Err(Error::ProcessMismatch {
            expected: self.process.clone(),
            actual: attached,
        })
    }

    /// Continues with results that were stored before.
    pub(crate) fn from_parts(
        process: ProcessIdentity,
        data_type: MemoryDataType,
        stage: u32,
        truncated: bool,
        results: Sparse,
    ) -> Self {
        Self {
            process,
            data_type,
            width: results.width(),
            // The addresses are listed, so nothing depends on it any more.
            alignment: 1,
            stage,
            truncated,
            statistics: ScanStatistics::default(),
            candidates: Candidates::Sparse(results),
        }
    }

    fn refine_dense(
        &self,
        memory: &dyn ProcessMemory,
        dense: &Dense,
        matcher: &dyn Matcher,
        control: &mut Control,
    ) -> Result<(Candidates, ScanStatistics)> {
        let total = dense.blocks.len() as u64;
        let mut completed = 0;
        let mut statistics = ScanStatistics::default();
        let mut kept = Dense::default();
        in_batches(
            dense.blocks.iter(),
            control,
            |block, workspace| {
                let len = block.data.len();
                workspace.read(memory, block.address, len)?;
                let mut statistics = ScanStatistics::default();
                statistics.record(len, &workspace.readable);
                let block = block.refine(
                    matcher,
                    self.alignment,
                    &workspace.buffer[..len],
                    &workspace.readable,
                    &mut workspace.found,
                );
                Ok((block, statistics))
            },
            |control, results| {
                for (block, read) in results {
                    statistics.add(read);
                    completed += 1;
                    if let Some(block) = block {
                        kept.push(block);
                    }
                }
                control.report(Progress {
                    completed,
                    total,
                    found: kept.count(),
                });
                true
            },
        )?;
        Ok((kept.into_smallest(self.width, self.alignment), statistics))
    }

    pub fn process(&self) -> &ProcessIdentity {
        &self.process
    }

    pub fn data_type(&self) -> MemoryDataType {
        self.data_type
    }

    /// Size of a value in bytes.
    pub(crate) fn width(&self) -> usize {
        self.width
    }

    /// Number of scans so far.
    pub fn stage(&self) -> u32 {
        self.stage
    }

    /// Whether the first scan stopped at the match limit, so that results are
    /// missing.
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// Statistics of the latest scan.
    pub fn statistics(&self) -> ScanStatistics {
        self.statistics
    }

    /// Number of addresses that met every condition so far.
    pub fn count(&self) -> u64 {
        match &self.candidates {
            Candidates::Sparse(sparse) => sparse.count(),
            Candidates::Dense(dense) => dense.count(),
        }
    }

    /// The results in ascending address order.
    pub fn results(&self) -> impl Iterator<Item = ScanResult> {
        let raw: Box<dyn Iterator<Item = (MemoryAddress, &[u8])>> = match &self.candidates {
            Candidates::Sparse(sparse) => Box::new(sparse.iter()),
            Candidates::Dense(dense) => Box::new(dense.iter(self.width, self.alignment)),
        };
        raw.filter_map(|(address, bytes)| {
            Some(ScanResult {
                address,
                value: Value::decode(self.data_type, bytes)?,
            })
        })
    }
}

fn refine_sparse(
    memory: &dyn ProcessMemory,
    sparse: &Sparse,
    width: usize,
    matcher: &dyn Matcher,
    control: &mut Control,
) -> Result<(Candidates, ScanStatistics)> {
    let addresses = &sparse.addresses;
    let total = addresses.len() as u64;
    let mut completed = 0;
    let mut statistics = ScanStatistics::default();
    let mut kept = Sparse::new(width);
    let tasks = (0..addresses.len())
        .step_by(CANDIDATES_PER_TASK)
        .map(|start| start..addresses.len().min(start + CANDIDATES_PER_TASK));
    in_batches(
        tasks,
        control,
        |task, workspace| {
            let mut kept = Sparse::new(width);
            let mut statistics = ScanStatistics::default();
            let mut start = task.start;
            while start < task.end {
                let base = addresses[start];
                let mut end = start + 1;
                while end < task.end
                    && addresses[end].get() - addresses[end - 1].get() <= MAX_GAP
                    && addresses[end].get() - base.get() < MAX_SPAN
                {
                    end += 1;
                }
                let len = (addresses[end - 1].get() - base.get()) as usize + width;
                workspace.read(memory, base, len)?;
                statistics.record(len, &workspace.readable);

                let mut readable = workspace.readable.iter().peekable();
                for (index, &address) in (start..).zip(&addresses[start..end]) {
                    let offset = (address.get() - base.get()) as usize;
                    // Both the addresses and the readable parts are in order.
                    while readable.next_if(|range| range.end <= offset).is_some() {}
                    let is_readable = readable
                        .peek()
                        .is_some_and(|range| range.start <= offset && offset + width <= range.end);
                    let current = &workspace.buffer[offset..offset + width];
                    if is_readable && matcher.test(current, Some(sparse.value(index))) {
                        kept.push(address, current);
                    }
                }
                start = end;
            }
            Ok((kept, statistics, task.len() as u64))
        },
        |control, results| {
            for (found, read, count) in results {
                kept.append(found);
                statistics.add(read);
                completed += count;
            }
            control.report(Progress {
                completed,
                total,
                found: kept.count(),
            });
            true
        },
    )?;
    Ok((Candidates::Sparse(kept), statistics))
}

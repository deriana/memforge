//! The search from a target back to the modules.
//!
//! It goes level by level. A level holds the places with a pointer that leads
//! close to a place of the level before. A place outside of the modules is only
//! used in the first level it appears in. That rules out cycles and keeps the
//! work in proportion to the number of pointers. A place in a module is the end
//! of the search anyway, so it can be the base of short and of long paths.

use std::collections::HashSet;
use std::ops::Range;
use std::time::{Duration, Instant};

use memforge_core::{
    AddressRange, Control, Error, MemoryAddress, MemoryRegion, ProcessMemory, Progress, Result,
};
use rayon::prelude::*;

use crate::index::Index;
use crate::layout::{Layout, check};
use crate::path::{Base, PointerPath};

/// Highest value of [`PointerScanOptions::max_depth`].
pub const MAX_DEPTH: usize = 10;

/// Highest value of the offsets in [`PointerScanOptions`].
pub const MAX_OFFSET: u64 = 1 << 24;

/// Paths of the same length from one base that are kept, so that others get their
/// turn.
const PATHS_PER_BASE: usize = 100;

/// Limits of a pointer scan. The defaults suit interactive use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerScanOptions {
    /// Most pointers on the way to the target.
    pub max_depth: usize,
    /// How far behind a pointer the next one, or the target, may be.
    pub max_offset: u64,
    /// The same for the memory before a pointer.
    pub max_negative_offset: u64,
    /// Only bases in modules whose name contains this, ignoring the case.
    pub module: Option<String>,
    /// The scan stops once this many paths were found.
    pub max_paths: usize,
    /// The scan fails if there are more pointers. Each takes up 16 bytes.
    pub max_pointers: usize,
    /// Most connections between pointers to look at. Each takes up 24 bytes.
    pub max_links: usize,
}

impl Default for PointerScanOptions {
    fn default() -> Self {
        Self {
            max_depth: 5,
            max_offset: 0x1000,
            max_negative_offset: 0,
            module: None,
            max_paths: 100_000,
            max_pointers: 50_000_000,
            max_links: 10_000_000,
        }
    }
}

impl PointerScanOptions {
    fn validate(&self) -> Result<()> {
        if !(1..=MAX_DEPTH).contains(&self.max_depth) {
            return Err(Error::InvalidInput(format!(
                "the depth has to be between 1 and {MAX_DEPTH}"
            )));
        }
        if self.max_offset.max(self.max_negative_offset) > MAX_OFFSET {
            return Err(Error::InvalidInput(format!(
                "an offset can be at most {MAX_OFFSET:#x}"
            )));
        }
        Ok(())
    }
}

/// What a scan found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerScan {
    /// All of them led to the target at the end of the scan. The shortest paths
    /// come first.
    pub paths: Vec<PointerPath>,
    /// Whether a limit left out some paths.
    pub truncated: bool,
    /// Pointers in the searched memory.
    pub pointers: u64,
    pub bytes_read: u64,
    pub duration: Duration,
}

/// A pointer that leads to an entry of the level before.
#[derive(Clone, Copy)]
struct Link {
    /// Where the pointer is.
    address: u64,
    offset: i64,
    /// Index in the level before.
    to: usize,
}

struct Entry {
    address: MemoryAddress,
    /// In the links of the same level.
    links: Range<usize>,
}

struct Level {
    entries: Vec<Entry>,
    links: Vec<Link>,
}

/// Finds paths from the modules to `target`.
///
/// Pointers are searched in `regions`, usually the writable ones.
pub fn scan(
    memory: &dyn ProcessMemory,
    layout: &Layout,
    regions: &[MemoryRegion],
    target: MemoryAddress,
    options: &PointerScanOptions,
    control: &mut Control,
) -> Result<PointerScan> {
    options.validate()?;
    let started = Instant::now();
    if layout.readable_around(target).is_none() {
        return Err(Error::Unreadable(AddressRange::new(target, 1)?));
    }
    let index = Index::build(memory, layout, regions, options.max_pointers, control)?;
    let mut search = Search {
        layout,
        index: &index,
        options,
        paths: Vec::new(),
        truncated: false,
    };
    search.run(target, control)?;
    let (mut paths, truncated) = (search.paths, search.truncated);

    // The process went on during the scan, so some may be out of date.
    let resolutions = check(memory, layout, &paths, control)?;
    let mut resolutions = resolutions.iter();
    paths.retain(|_| resolutions.next().and_then(|entry| entry.target()) == Some(target));
    Ok(PointerScan {
        paths,
        truncated,
        pointers: index.pointers.len() as u64,
        bytes_read: index.bytes_read,
        duration: started.elapsed(),
    })
}

struct Search<'a> {
    layout: &'a Layout,
    index: &'a Index,
    options: &'a PointerScanOptions,
    paths: Vec<PointerPath>,
    truncated: bool,
}

impl Search<'_> {
    fn run(&mut self, target: MemoryAddress, control: &mut Control) -> Result<()> {
        if let Some(base) = self.layout.base_of(target) {
            let offsets = Vec::new();
            self.paths.push(PointerPath { base, offsets });
            return Ok(());
        }
        let mut visited = HashSet::from([target.get()]);
        let mut remaining = self.options.max_links;
        let mut levels = vec![Level {
            entries: vec![Entry {
                address: target,
                links: 0..0,
            }],
            links: Vec::new(),
        }];
        for depth in 1..=self.options.max_depth {
            let links = self.links_to(&levels[depth - 1], &mut remaining, control)?;
            let level = group(links, &mut visited, self.layout);
            if level.entries.is_empty() {
                break;
            }
            levels.push(level);
            self.collect_paths(&levels, control)?;
            control.report(Progress {
                completed: depth as u64,
                total: self.options.max_depth as u64,
                found: self.paths.len() as u64,
            });
            if self.paths.len() >= self.options.max_paths || remaining == 0 {
                self.truncated = true;
                break;
            }
        }
        Ok(())
    }

    /// The pointers that lead to `level`.
    fn links_to(
        &mut self,
        level: &Level,
        remaining: &mut usize,
        control: &Control,
    ) -> Result<Vec<Link>> {
        // Count first, so that the limit holds before memory is used.
        let mut sources: Vec<(usize, Range<usize>)> = Vec::new();
        for (to, entry) in level.entries.iter().enumerate() {
            if to % 4096 == 0 {
                control.cancellation().check()?;
            }
            // A path begins at the first module on the way.
            if self.layout.is_static(entry.address) {
                continue;
            }
            let mut found = self.pointers_to(entry.address);
            if found.len() > *remaining {
                found.end = found.start + *remaining;
                self.truncated = true;
            }
            *remaining -= found.len();
            if !found.is_empty() {
                sources.push((to, found));
            }
            if *remaining == 0 {
                break;
            }
        }
        let mut links: Vec<Link> = sources
            .into_par_iter()
            .flat_map_iter(|(to, found)| {
                let target = level.entries[to].address.get();
                self.index.pointers[found].iter().map(move |pointer| Link {
                    address: pointer.address,
                    // Limited by MAX_OFFSET in both directions.
                    offset: target.wrapping_sub(pointer.value) as i64,
                    to,
                })
            })
            .collect();
        control.cancellation().check()?;
        links.par_sort_unstable_by_key(|link| {
            (
                link.address,
                link.offset.unsigned_abs(),
                link.offset,
                link.to,
            )
        });
        Ok(links)
    }

    /// Pointers from which an offset within the limits leads to `address`,
    /// without leaving the memory around it.
    fn pointers_to(&self, address: MemoryAddress) -> Range<usize> {
        let Some(range) = self.layout.readable_around(address) else {
            return 0..0;
        };
        let address = address.get();
        let first = address.saturating_sub(self.options.max_offset);
        let last = address.saturating_add(self.options.max_negative_offset);
        self.index.between(
            first.max(range.start().get()),
            last.min(range.end().get() - 1),
        )
    }

    /// Adds the paths that begin in the last level.
    fn collect_paths(&mut self, levels: &[Level], control: &Control) -> Result<()> {
        let Some(level) = levels.last() else {
            return Ok(());
        };
        let wanted = self.options.module.as_deref().map(str::to_lowercase);
        for (position, entry) in level.entries.iter().enumerate() {
            if position % 4096 == 0 {
                control.cancellation().check()?;
            }
            let Some(base) = self.layout.base_of(entry.address) else {
                continue;
            };
            if let (Some(wanted), Base::Module { name, .. }) = (&wanted, &base)
                && !name.to_lowercase().contains(wanted)
            {
                continue;
            }
            let left = self.options.max_paths - self.paths.len();
            if left == 0 {
                self.truncated = true;
                break;
            }
            let mut offsets = Vec::with_capacity(levels.len() - 1);
            let mut found = Vec::new();
            let limit = left.min(PATHS_PER_BASE);
            if !follow(levels, position, &mut offsets, &mut found, limit) {
                self.truncated = true;
            }
            self.paths.extend(found.into_iter().map(|offsets| {
                let base = base.clone();
                PointerPath { base, offsets }
            }));
        }
        Ok(())
    }
}

/// Collects the offsets of all ways from an entry of the last level to the
/// first one. Returns whether there were not more than `limit`. The recursion
/// is as deep as there are levels.
fn follow(
    levels: &[Level],
    position: usize,
    offsets: &mut Vec<i64>,
    found: &mut Vec<Vec<i64>>,
    limit: usize,
) -> bool {
    let Some((level, before)) = levels.split_last().filter(|(_, rest)| !rest.is_empty()) else {
        if found.len() >= limit {
            return false;
        }
        found.push(offsets.clone());
        return true;
    };
    for link in &level.links[level.entries[position].links.clone()] {
        offsets.push(link.offset);
        let complete = follow(before, link.to, offsets, found, limit);
        offsets.pop();
        if !complete {
            return false;
        }
    }
    true
}

/// Makes a level of the places that no earlier level has, and of all bases. A
/// short path from a base is often there by chance, and must not hide the longer
/// one that works after a restart.
fn group(mut links: Vec<Link>, visited: &mut HashSet<u64>, layout: &Layout) -> Level {
    links.retain(|link| {
        !visited.contains(&link.address) || layout.is_static(MemoryAddress::new(link.address))
    });
    let mut entries: Vec<Entry> = Vec::new();
    for (index, link) in links.iter().enumerate() {
        match entries.last_mut() {
            Some(last) if last.address.get() == link.address => last.links.end = index + 1,
            _ => {
                visited.insert(link.address);
                entries.push(Entry {
                    address: MemoryAddress::new(link.address),
                    links: index..index + 1,
                });
            }
        }
    }
    Level { entries, links }
}

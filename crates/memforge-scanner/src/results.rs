//! Storage of the candidates between two scans.
//!
//! Few candidates are kept as a list of addresses and values. After a scan for
//! an unknown value nearly every address is a candidate, and a list would need
//! several times the memory being scanned. Then the memory itself is kept, with
//! one bit per address.

use memforge_core::MemoryAddress;

use crate::comparison::{Matcher, Offsets};
use crate::engine::{Collection, Segment};

/// Offsets of the aligned addresses of a segment, or `None` if it has none.
pub(crate) fn aligned_offsets(
    address: MemoryAddress,
    limit: usize,
    alignment: u64,
) -> Option<Offsets> {
    let first = address.align_up(alignment)?.offset_from(address)?;
    let first = usize::try_from(first).ok().filter(|first| *first < limit)?;
    Some(Offsets {
        first,
        limit,
        step: usize::try_from(alignment).unwrap_or(usize::MAX),
    })
}

/// Candidates as a list, in ascending address order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sparse {
    width: usize,
    pub addresses: Vec<MemoryAddress>,
    /// `width` bytes for each address.
    values: Vec<u8>,
}

impl Sparse {
    pub fn new(width: usize) -> Self {
        Self {
            width,
            addresses: Vec::new(),
            values: Vec::new(),
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn push(&mut self, address: MemoryAddress, value: &[u8]) {
        self.addresses.push(address);
        self.values.extend_from_slice(value);
    }

    pub fn value(&self, index: usize) -> &[u8] {
        &self.values[index * self.width..(index + 1) * self.width]
    }

    pub fn iter(&self) -> impl Iterator<Item = (MemoryAddress, &[u8])> {
        self.addresses
            .iter()
            .copied()
            .zip(self.values.chunks_exact(self.width))
    }
}

impl Collection for Sparse {
    fn count(&self) -> u64 {
        self.addresses.len() as u64
    }

    fn append(&mut self, mut other: Self) {
        self.addresses.append(&mut other.addresses);
        self.values.append(&mut other.values);
    }

    fn truncate(&mut self, count: usize) {
        self.addresses.truncate(count);
        self.values.truncate(count.saturating_mul(self.width));
    }
}

/// A piece of memory in which some of the aligned addresses are candidates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DenseBlock {
    pub address: MemoryAddress,
    pub data: Vec<u8>,
    /// Candidates start below this offset.
    limit: usize,
    /// One bit for each aligned address, or `None` while all are candidates.
    alive: Option<Vec<u64>>,
    count: u64,
}

impl DenseBlock {
    /// Every aligned address of the segment, or `None` if there is none.
    pub fn new(segment: &Segment, width: usize, alignment: u64) -> Option<Self> {
        // Values have to end within the data.
        let limit = segment
            .limit
            .min((segment.data.len() + 1).checked_sub(width)?);
        let offsets = aligned_offsets(segment.address, limit, alignment)?;
        Some(Self {
            address: segment.address,
            data: segment.data.to_vec(),
            limit,
            alive: None,
            count: (limit - offsets.first).div_ceil(offsets.step) as u64,
        })
    }

    /// Keeps the candidates that satisfy `matcher`, given the current contents
    /// of the block, of which only the `readable` parts are valid.
    pub fn refine(
        &self,
        matcher: &dyn Matcher,
        alignment: u64,
        current: &[u8],
        readable: &[std::ops::Range<usize>],
        found: &mut Vec<usize>,
    ) -> Option<Self> {
        let all = aligned_offsets(self.address, self.limit, alignment)?;
        let mut alive = vec![0u64; (self.limit - all.first).div_ceil(all.step).div_ceil(64)];
        let mut count = 0;
        for range in readable {
            let address = self.address.checked_add(range.start as u64)?;
            let limit = self.limit.min(range.end).saturating_sub(range.start);
            let Some(offsets) = aligned_offsets(address, limit, alignment) else {
                continue;
            };
            found.clear();
            matcher.find(
                &current[range.clone()],
                Some(&self.data[range.clone()]),
                offsets,
                found,
            );
            for offset in found.iter() {
                let slot = (range.start + offset - all.first) / all.step;
                if self.is_alive(slot) {
                    alive[slot / 64] |= 1 << (slot % 64);
                    count += 1;
                }
            }
        }
        (count > 0).then(|| Self {
            address: self.address,
            data: current.to_vec(),
            limit: self.limit,
            alive: Some(alive),
            count,
        })
    }

    fn is_alive(&self, slot: usize) -> bool {
        self.alive
            .as_ref()
            .is_none_or(|alive| alive[slot / 64] >> (slot % 64) & 1 == 1)
    }

    fn iter(&self, width: usize, alignment: u64) -> impl Iterator<Item = (MemoryAddress, &[u8])> {
        aligned_offsets(self.address, self.limit, alignment)
            .into_iter()
            .flat_map(|offsets| (offsets.first..offsets.limit).step_by(offsets.step))
            .enumerate()
            .filter(|(slot, _)| self.is_alive(*slot))
            .map(move |(_, offset)| {
                let address = MemoryAddress::new(self.address.get() + offset as u64);
                (address, &self.data[offset..offset + width])
            })
    }
}

/// Candidates as copies of the memory they are in, in ascending address order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Dense {
    pub blocks: Vec<DenseBlock>,
    count: u64,
}

impl Dense {
    pub fn push(&mut self, block: DenseBlock) {
        self.count += block.count;
        self.blocks.push(block);
    }

    pub fn iter(
        &self,
        width: usize,
        alignment: u64,
    ) -> impl Iterator<Item = (MemoryAddress, &[u8])> {
        self.blocks
            .iter()
            .flat_map(move |block| block.iter(width, alignment))
    }

    /// Turns the candidates into a list if that takes less memory.
    pub fn into_smallest(self, width: usize, alignment: u64) -> Candidates {
        let dense: u64 = self
            .blocks
            .iter()
            .map(|block| block.data.len() as u64)
            .sum();
        let sparse = self.count * (size_of::<MemoryAddress>() + width) as u64;
        if sparse >= dense {
            return Candidates::Dense(self);
        }
        let mut list = Sparse::new(width);
        for (address, value) in self.iter(width, alignment) {
            list.push(address, value);
        }
        Candidates::Sparse(list)
    }
}

impl Collection for Dense {
    fn count(&self) -> u64 {
        self.count
    }

    fn append(&mut self, mut other: Self) {
        self.count += other.count;
        self.blocks.append(&mut other.blocks);
    }

    /// Never needed, as the size is limited before the scan.
    fn truncate(&mut self, _count: usize) {}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Candidates {
    Sparse(Sparse),
    Dense(Dense),
}

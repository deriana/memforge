//! A snapshot that can be read like a process.

use std::io::Read;

use memforge_core::{
    AddressRange, Control, Error, MemoryAddress, MemoryRegion, ProcessInfo, ProcessMemory, Result,
};

use crate::codec::invalid;
use crate::metadata::SnapshotMetadata;
use crate::reader::SnapshotReader;

/// The contents of a snapshot, held in memory.
pub struct SnapshotMemory {
    metadata: SnapshotMetadata,
    /// Pieces without gaps inside, in ascending address order.
    pieces: Vec<(MemoryAddress, Vec<u8>)>,
}

impl SnapshotMemory {
    /// Reads a whole snapshot and verifies it.
    ///
    /// Fails if it holds more than `max_bytes`, or if its values have another
    /// byte order than this computer.
    pub fn load<R: Read>(
        mut reader: SnapshotReader<R>,
        max_bytes: u64,
        control: &mut Control,
    ) -> Result<Self> {
        if reader.metadata().big_endian != cfg!(target_endian = "big") {
            return Err(invalid("it is from a computer with another byte order"));
        }
        let mut pieces: Vec<(MemoryAddress, Vec<u8>)> = Vec::new();
        let mut size = 0;
        while let Some(chunk) = reader.next_chunk()? {
            control.cancellation().check()?;
            size += chunk.data.len() as u64;
            if size > max_bytes {
                return Err(Error::LimitExceeded(format!(
                    "the snapshot holds more than {max_bytes} bytes"
                )));
            }
            match pieces.last_mut() {
                Some((start, data))
                    if start.checked_add(data.len() as u64) == Some(chunk.address) =>
                {
                    data.extend_from_slice(chunk.data);
                }
                _ => pieces.push((chunk.address, chunk.data.to_vec())),
            }
            control.report(reader.progress(0));
        }
        Ok(Self {
            metadata: reader.into_info()?.metadata,
            pieces,
        })
    }

    pub fn metadata(&self) -> &SnapshotMetadata {
        &self.metadata
    }
}

impl ProcessMemory for SnapshotMemory {
    fn process(&self) -> &ProcessInfo {
        &self.metadata.process
    }

    /// Only the regions that were captured.
    fn regions(&self) -> Result<Vec<MemoryRegion>> {
        Ok(self.metadata.captured_regions.clone())
    }

    fn read(&self, address: MemoryAddress, buffer: &mut [u8]) -> Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let next = self.pieces.partition_point(|(start, _)| *start <= address);
        let rest = next.checked_sub(1).and_then(|index| {
            let (start, data) = &self.pieces[index];
            let offset = usize::try_from(address.offset_from(*start)?).ok()?;
            data.get(offset..).filter(|rest| !rest.is_empty())
        });
        let Some(rest) = rest else {
            let range = AddressRange::new(address, buffer.len() as u64)?;
            return Err(Error::Unreadable(range));
        };
        let count = rest.len().min(buffer.len());
        buffer[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }
}

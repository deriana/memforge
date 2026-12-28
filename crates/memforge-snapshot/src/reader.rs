//! Reading a snapshot.

use std::fmt;
use std::io::{Read, Write};

use lz4_flex::block;
use memforge_core::{AddressRange, Control, Error, MemoryAddress, Progress, Result};

use crate::codec::{
    Hashing, MAGIC, MAX_CHUNK, MAX_METADATA, TAG_END, TAG_LZ4, TAG_RAW, invalid, read_exact,
    write_all,
};
use crate::metadata::{FORMAT_VERSION, SnapshotMetadata};

/// SHA-256 of the file up to the hash itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntegrityHash(pub [u8; 32]);

impl fmt::Display for IntegrityHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// What is known about a snapshot once it was read or written completely.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotInfo {
    pub metadata: SnapshotMetadata,
    pub captured_bytes: u64,
    pub integrity_hash: IntegrityHash,
}

/// A contiguous piece of captured memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunk<'a> {
    pub address: MemoryAddress,
    pub data: &'a [u8],
}

/// Reads a snapshot piece by piece.
///
/// The hash is at the end of the file. Until [`next_chunk`](Self::next_chunk)
/// has returned `None`, the contents may turn out to be damaged.
pub struct SnapshotReader<R> {
    input: Hashing<R>,
    metadata: SnapshotMetadata,
    /// First address that the next chunk may start at.
    position: MemoryAddress,
    /// Region that the latest chunk was in.
    region: usize,
    stored: Vec<u8>,
    data: Vec<u8>,
    captured: u64,
    hash: Option<IntegrityHash>,
}

impl<R: Read> SnapshotReader<R> {
    /// Reads the metadata.
    pub fn new(input: R) -> Result<Self> {
        let mut input = Hashing::new(input);
        if &input.array::<8>()? != MAGIC {
            return Err(invalid("it is not a MemForge snapshot"));
        }
        let version = u32::from_le_bytes(input.array()?);
        if version == 0 || version > FORMAT_VERSION {
            return Err(invalid(format!(
                "it uses format version {version}, but this build only knows versions up to \
                 {FORMAT_VERSION}"
            )));
        }
        let length = u32::from_le_bytes(input.array()?) as usize;
        if length > MAX_METADATA {
            return Err(invalid("the metadata is too long"));
        }
        let encoded = input.bytes(length)?;
        Ok(Self {
            input,
            metadata: SnapshotMetadata::decode(version, &encoded)?,
            position: MemoryAddress::new(0),
            region: 0,
            stored: Vec::new(),
            data: Vec::new(),
            captured: 0,
            hash: None,
        })
    }

    pub fn metadata(&self) -> &SnapshotMetadata {
        &self.metadata
    }

    /// The next piece in ascending address order, or `None` once the whole file
    /// was read and its hash was found to be right.
    pub fn next_chunk(&mut self) -> Result<Option<Chunk<'_>>> {
        if self.hash.is_some() {
            return Ok(None);
        }
        let [tag] = self.input.array()?;
        if tag == TAG_END {
            self.finish()?;
            return Ok(None);
        }
        let address = MemoryAddress::new(u64::from_le_bytes(self.input.array()?));
        let len = u32::from_le_bytes(self.input.array()?) as usize;
        let stored = u32::from_le_bytes(self.input.array()?) as usize;
        let expected = match tag {
            TAG_RAW => stored == len,
            TAG_LZ4 => stored <= block::get_maximum_output_size(MAX_CHUNK),
            _ => return Err(invalid("it contains an unknown kind of data")),
        };
        if !expected || len > MAX_CHUNK {
            return Err(invalid("a piece of memory has an impossible size"));
        }
        let range = AddressRange::new(address, len as u64)
            .map_err(|_| invalid("a piece of memory has an impossible address"))?;
        self.check_position(range)?;

        // The sizes were checked, so the buffers stay small.
        self.data.resize(len, 0);
        if tag == TAG_RAW {
            self.input.read(&mut self.data)?;
        } else {
            self.stored.resize(stored, 0);
            self.input.read(&mut self.stored)?;
            if block::decompress_into(&self.stored, &mut self.data).ok() != Some(len) {
                return Err(invalid("a piece of memory cannot be decompressed"));
            }
        }
        self.captured += len as u64;
        Ok(Some(Chunk {
            address,
            data: &self.data,
        }))
    }

    /// Checks that a chunk follows the one before and lies in a region.
    fn check_position(&mut self, range: AddressRange) -> Result<()> {
        let regions = &self.metadata.captured_regions;
        while regions
            .get(self.region)
            .is_some_and(|region| region.range.end() <= range.start())
        {
            self.region += 1;
        }
        let inside = regions
            .get(self.region)
            .is_some_and(|region| region.range.contains_range(range));
        if !inside || range.start() < self.position {
            return Err(invalid(
                "a piece of memory is out of order or outside the captured regions",
            ));
        }
        self.position = range.end();
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        let actual = self.input.hash();
        let mut expected = [0; 32];
        read_exact(self.input.inner(), &mut expected)?;
        if actual != expected {
            return Err(invalid("it is damaged: the integrity hash does not match"));
        }
        let rest = self
            .input
            .inner()
            .read(&mut [0])
            .map_err(|error| Error::os("read the snapshot", error))?;
        if rest != 0 {
            return Err(invalid("there is unexpected data at the end"));
        }
        self.hash = Some(IntegrityHash(actual));
        Ok(())
    }

    /// Reads whatever is left, which verifies the snapshot.
    pub fn verify(mut self, control: &mut Control) -> Result<SnapshotInfo> {
        while self.next_chunk()?.is_some() {
            control.cancellation().check()?;
            control.report(self.progress(0));
        }
        self.into_info()
    }

    pub(crate) fn progress(&self, found: u64) -> Progress {
        Progress {
            completed: self.captured,
            total: self.metadata.readable_bytes(),
            found,
        }
    }

    /// Fails if the end was not reached.
    pub(crate) fn into_info(self) -> Result<SnapshotInfo> {
        let integrity_hash = self
            .hash
            .ok_or_else(|| invalid("it was not read completely"))?;
        Ok(SnapshotInfo {
            metadata: self.metadata,
            captured_bytes: self.captured,
            integrity_hash,
        })
    }
}

/// Copies the bytes in `range` to `out` and verifies the whole snapshot.
///
/// Fails if a part of the range was not captured. What was written until then
/// has to be discarded.
pub fn extract<R: Read>(
    mut snapshot: SnapshotReader<R>,
    range: AddressRange,
    out: &mut dyn Write,
    control: &mut Control,
) -> Result<SnapshotInfo> {
    let mut next = range.start();
    while let Some(chunk) = snapshot.next_chunk()? {
        control.cancellation().check()?;
        // A chunk is never empty.
        let chunk_range = AddressRange::new(chunk.address, chunk.data.len() as u64)?;
        if let Some(part) = chunk_range.intersection(range) {
            if part.start() != next {
                break;
            }
            let start = (part.start().get() - chunk.address.get()) as usize;
            write_all(
                &mut &mut *out,
                &chunk.data[start..start + part.size() as usize],
            )?;
            next = part.end();
        }
        control.report(snapshot.progress(0));
    }
    if next != range.end() {
        return Err(Error::InvalidInput(format!(
            "the snapshot does not contain all of {range}; {next} is missing"
        )));
    }
    snapshot.into_info()
}

//! Writing a snapshot.

use std::io::Write;

use lz4_flex::block;
use memforge_core::reading::read_with_holes;
use memforge_core::{Control, Error, MemoryAddress, MemoryRegion, ProcessMemory, Progress, Result};

use crate::codec::{Hashing, MAGIC, MAX_CHUNK, MAX_METADATA, TAG_END, TAG_LZ4, TAG_RAW, write_all};
use crate::metadata::SnapshotMetadata;
use crate::reader::{IntegrityHash, SnapshotInfo};

/// Memory that is read and compressed at once.
const CHUNK: usize = 256 * 1024;
const _: () = assert!(CHUNK <= MAX_CHUNK);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureOptions {
    pub compress: bool,
    /// The capture is refused if the regions hold more than this.
    pub max_bytes: u64,
}

impl Default for CaptureOptions {
    fn default() -> Self {
        Self {
            compress: true,
            max_bytes: 1 << 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureSummary {
    pub info: SnapshotInfo,
    /// Memory in readable regions that could not be read after all.
    pub bytes_unreadable: u64,
}

/// Writes the readable parts of `regions` to `out`.
///
/// The process keeps running, so the parts are captured moments apart.
pub fn capture(
    memory: &dyn ProcessMemory,
    regions: &[MemoryRegion],
    options: &CaptureOptions,
    out: impl Write,
    control: &mut Control,
) -> Result<CaptureSummary> {
    let metadata = SnapshotMetadata::new(memory.process(), regions.to_vec());
    let total = metadata.readable_bytes();
    if total == 0 {
        return Err(Error::InvalidInput(
            "none of the selected regions is readable".into(),
        ));
    }
    if total > options.max_bytes {
        return Err(Error::LimitExceeded(format!(
            "the selected regions hold {total} bytes, but the limit is {}; \
             select fewer regions or raise the limit",
            options.max_bytes
        )));
    }

    let encoded = metadata.encode()?;
    let length = u32::try_from(encoded.len())
        .ok()
        .filter(|_| encoded.len() <= MAX_METADATA)
        .ok_or_else(|| Error::LimitExceeded("the list of regions is too long".into()))?;
    let mut out = Hashing::new(out);
    out.write(MAGIC)?;
    out.write(&metadata.format_version.to_le_bytes())?;
    out.write(&length.to_le_bytes())?;
    out.write(&encoded)?;

    let mut buffer = vec![0; CHUNK];
    let mut packed = vec![0; block::get_maximum_output_size(CHUNK)];
    let mut readable = Vec::new();
    let (mut completed, mut captured) = (0, 0);
    let readable_regions = metadata
        .captured_regions
        .iter()
        .filter(|region| region.is_readable());
    for region in readable_regions {
        let mut address = region.range.start();
        while let Some(left) = region.range.end().offset_from(address).filter(|n| *n > 0) {
            control.cancellation().check()?;
            let len = usize::try_from(left).map_or(CHUNK, |left| left.min(CHUNK));
            read_with_holes(memory, address, &mut buffer[..len], &mut readable)?;
            for part in &readable {
                let start = MemoryAddress::new(address.get() + part.start as u64);
                let data = &buffer[part.clone()];
                write_chunk(&mut out, start, data, options.compress, &mut packed)?;
                captured += part.len() as u64;
            }
            completed += len as u64;
            control.report(Progress {
                completed,
                total,
                found: 0,
            });
            address = MemoryAddress::new(address.get() + len as u64);
        }
    }
    out.write(&[TAG_END])?;
    let hash = out.hash();
    write_all(out.inner(), &hash)?;
    out.inner()
        .flush()
        .map_err(|error| Error::os("write the file", error))?;
    Ok(CaptureSummary {
        info: SnapshotInfo {
            metadata,
            captured_bytes: captured,
            integrity_hash: IntegrityHash(hash),
        },
        bytes_unreadable: total - captured,
    })
}

fn write_chunk(
    out: &mut Hashing<impl Write>,
    address: MemoryAddress,
    data: &[u8],
    compress: bool,
    packed: &mut [u8],
) -> Result<()> {
    // `packed` always has room, but storing the data as it is works regardless.
    let compressed = compress
        .then(|| block::compress_into(data, packed).ok())
        .flatten()
        .filter(|len| *len < data.len());
    let (tag, stored) = match compressed {
        Some(len) => (TAG_LZ4, &packed[..len]),
        None => (TAG_RAW, data),
    };
    out.write(&[tag])?;
    out.write(&address.get().to_le_bytes())?;
    // Both are at most `MAX_CHUNK`.
    out.write(&(data.len() as u32).to_le_bytes())?;
    out.write(&(stored.len() as u32).to_le_bytes())?;
    out.write(stored)
}

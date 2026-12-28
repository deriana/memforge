//! What a snapshot records about its origin.

use std::time::{SystemTime, UNIX_EPOCH};

use memforge_core::{
    AddressRange, MemoryAddress, MemoryPermissions, MemoryRegion, MemoryState, MemoryType,
    ProcessArchitecture, ProcessId, ProcessInfo, Result,
};

use crate::codec::{Fields, invalid, put_optional, put_string};

/// Version of the file format that this build writes.
///
/// A change to the format raises it. Readers keep support for every earlier
/// version and refuse later ones.
pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotMetadata {
    pub format_version: u32,
    /// When the capture began, in seconds since the Unix epoch.
    pub timestamp: u64,
    /// The process, without its owner and parent.
    pub process: ProcessInfo,
    pub operating_system: String,
    /// Byte order of the values in memory.
    pub big_endian: bool,
    /// The selected regions in ascending order. Parts of them may be missing
    /// from the snapshot because they could not be read.
    pub captured_regions: Vec<MemoryRegion>,
}

impl SnapshotMetadata {
    pub(crate) fn new(process: &ProcessInfo, mut regions: Vec<MemoryRegion>) -> Self {
        regions.sort_unstable_by_key(|region| region.range);
        Self {
            format_version: FORMAT_VERSION,
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs()),
            process: ProcessInfo {
                owner: None,
                parent_pid: None,
                ..process.clone()
            },
            operating_system: std::env::consts::OS.into(),
            big_endian: cfg!(target_endian = "big"),
            captured_regions: regions,
        }
    }

    /// Size of the regions that were readable by their permissions.
    pub fn readable_bytes(&self) -> u64 {
        self.captured_regions
            .iter()
            .filter(|region| region.is_readable())
            .fold(0, |sum, region| sum.saturating_add(region.range.size()))
    }

    pub(crate) fn encode(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        out.extend(self.timestamp.to_le_bytes());
        out.extend(self.process.pid.get().to_le_bytes());
        put_string(&mut out, &self.process.name)?;
        put_optional(&mut out, self.process.path.as_deref(), put_string)?;
        out.push(match self.process.architecture {
            None => 0,
            Some(ProcessArchitecture::X86) => 1,
            Some(ProcessArchitecture::X86_64) => 2,
            Some(ProcessArchitecture::Arm) => 3,
            Some(ProcessArchitecture::Arm64) => 4,
            Some(ProcessArchitecture::Riscv64) => 5,
        });
        put_optional(&mut out, self.process.start_time, |out, time| {
            out.extend(time.to_le_bytes());
            Ok(())
        })?;
        put_string(&mut out, &self.operating_system)?;
        out.push(u8::from(self.big_endian));
        out.extend((self.captured_regions.len() as u64).to_le_bytes());
        for region in &self.captured_regions {
            encode_region(&mut out, region)?;
        }
        Ok(out)
    }

    pub(crate) fn decode(format_version: u32, bytes: &[u8]) -> Result<Self> {
        let mut fields = Fields(bytes);
        let timestamp = fields.u64()?;
        let mut process = ProcessInfo::new(ProcessId::new(fields.u32()?), fields.string()?);
        process.path = fields.optional(Fields::string)?;
        process.architecture = match fields.u8()? {
            0 => None,
            1 => Some(ProcessArchitecture::X86),
            2 => Some(ProcessArchitecture::X86_64),
            3 => Some(ProcessArchitecture::Arm),
            4 => Some(ProcessArchitecture::Arm64),
            5 => Some(ProcessArchitecture::Riscv64),
            _ => return Err(invalid("the process architecture is unknown")),
        };
        process.start_time = fields.optional(Fields::u64)?;
        let operating_system = fields.string()?;
        let big_endian = fields.u8()? != 0;
        let count = fields.u64()?;
        let mut captured_regions: Vec<MemoryRegion> = Vec::new();
        // Every region takes up space in the metadata, which limits the loop.
        for _ in 0..count {
            let region = decode_region(&mut fields)?;
            let previous = captured_regions.last();
            if previous.is_some_and(|previous| previous.range.end() > region.range.start()) {
                return Err(invalid("the regions overlap or are out of order"));
            }
            captured_regions.push(region);
        }
        if !fields.0.is_empty() {
            return Err(invalid("the metadata is longer than expected"));
        }
        Ok(Self {
            format_version,
            timestamp,
            process,
            operating_system,
            big_endian,
            captured_regions,
        })
    }
}

fn encode_region(out: &mut Vec<u8>, region: &MemoryRegion) -> Result<()> {
    out.extend(region.range.start().get().to_le_bytes());
    out.extend(region.range.size().to_le_bytes());
    out.push(match region.state {
        MemoryState::Committed => 0,
        MemoryState::Reserved => 1,
    });
    out.push(match region.memory_type {
        MemoryType::Unknown => 0,
        MemoryType::Anonymous => 1,
        MemoryType::Mapped => 2,
        MemoryType::Image => 3,
    });
    let flags = [
        region.permissions.read,
        region.permissions.write,
        region.permissions.execute,
        region.guarded,
        region.shared.is_some(),
        region.shared == Some(true),
    ];
    out.push(
        flags
            .iter()
            .enumerate()
            .fold(0, |bits, (index, set)| bits | u8::from(*set) << index),
    );
    put_optional(out, region.backing.as_deref(), put_string)?;
    put_optional(out, region.label.as_deref(), put_string)
}

fn decode_region(fields: &mut Fields) -> Result<MemoryRegion> {
    let start = MemoryAddress::new(fields.u64()?);
    let range = AddressRange::new(start, fields.u64()?)
        .map_err(|_| invalid("a region is outside the address space"))?;
    let state = match fields.u8()? {
        0 => MemoryState::Committed,
        1 => MemoryState::Reserved,
        _ => return Err(invalid("a region has an unknown state")),
    };
    let memory_type = match fields.u8()? {
        0 => MemoryType::Unknown,
        1 => MemoryType::Anonymous,
        2 => MemoryType::Mapped,
        3 => MemoryType::Image,
        _ => return Err(invalid("a region has an unknown type")),
    };
    let flags = fields.u8()?;
    let set = |index: u8| flags >> index & 1 == 1;
    Ok(MemoryRegion {
        range,
        state,
        memory_type,
        permissions: MemoryPermissions::new(set(0), set(1), set(2)),
        // The format does not hold these two.
        initial_permissions: None,
        copy_on_write: None,
        guarded: set(3),
        shared: set(4).then_some(set(5)),
        backing: fields.optional(Fields::string)?,
        label: fields.optional(Fields::string)?,
    })
}

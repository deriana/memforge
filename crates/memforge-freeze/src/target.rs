//! Looks at a value and puts it back if necessary.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use memforge_core::{AddressRange, Error, MemoryRegion, Result, WritableMemory};
use memforge_memory::{Verification, WriteOptions, WriteReport};

use crate::FreezeStatus;

/// Listing the regions takes many calls and a write only one, so entries that
/// are written shortly after each other share a list. The backends respect the
/// protection at the time of the write in any case.
const REGIONS_MAX_AGE: Duration = Duration::from_millis(100);

/// An open process, shared by its entries.
pub(crate) struct Target {
    pub memory: Box<dyn WritableMemory>,
    regions: Mutex<Option<(Instant, Vec<MemoryRegion>)>>,
}

impl Target {
    pub fn new(memory: Box<dyn WritableMemory>) -> Self {
        Self {
            memory,
            regions: Mutex::default(),
        }
    }

    fn write(&self, job: &Job, fresh: bool) -> Result<WriteReport> {
        let mut cached = self.regions.lock().unwrap_or_else(PoisonError::into_inner);
        let regions = match cached.take() {
            Some((listed, regions)) if !fresh && listed.elapsed() < REGIONS_MAX_AGE => {
                (listed, regions)
            }
            _ => {
                let regions = self.memory.regions()?;
                (Instant::now(), regions)
            }
        };
        let (_, regions) = cached.insert(regions);
        let options = WriteOptions {
            allow_shared: job.allow_shared,
            expected: None,
            ..WriteOptions::default()
        };
        let address = job.range.start();
        memforge_memory::write_within(self.memory.as_ref(), regions, address, &job.bytes, &options)
    }
}

/// One look at an entry.
pub(crate) struct Job {
    pub target: Arc<Target>,
    pub range: AddressRange,
    pub bytes: Vec<u8>,
    pub allow_shared: bool,
    /// Whether to write at all.
    pub enabled: bool,
}

pub(crate) struct Outcome {
    pub status: FreezeStatus,
    pub current: Option<Vec<u8>>,
    pub written: bool,
}

impl Job {
    pub fn run(&self) -> Outcome {
        let mut buffer = vec![0; self.bytes.len()];
        let current = match self.target.memory.read(self.range.start(), &mut buffer) {
            Ok(count) if count == buffer.len() => Some(buffer),
            Ok(_) | Err(Error::Unreadable(_)) => None,
            Err(error) => return failed(&error, None),
        };
        let unchanged = |status| Outcome {
            status,
            current: current.clone(),
            written: false,
        };
        if !self.enabled {
            return unchanged(FreezeStatus::Off);
        }
        if current.as_ref() == Some(&self.bytes) {
            return unchanged(FreezeStatus::Holding);
        }
        // Memory that cannot be read may just have been released.
        match self.target.write(self, current.is_none()) {
            Ok(report) => Outcome {
                status: FreezeStatus::Holding,
                current: match report.verification {
                    Verification::Confirmed => Some(self.bytes.clone()),
                    Verification::Different(bytes) => Some(bytes),
                    Verification::Unreadable => None,
                },
                written: true,
            },
            Err(error) => failed(&error, current),
        }
    }
}

fn failed(error: &Error, current: Option<Vec<u8>>) -> Outcome {
    let status = match error {
        Error::ProcessExited(_) | Error::ProcessNotFound(_) => FreezeStatus::Exited,
        error => FreezeStatus::Failed(error.to_string()),
    };
    Outcome {
        status,
        current,
        written: false,
    }
}

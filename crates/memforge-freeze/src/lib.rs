//! Keeps values in the memory of a process at a chosen value.
//!
//! A [`Freezer`] looks after any number of entries with a single thread. It
//! writes only through `memforge-memory`, so the same checks apply as for a
//! single change.

#![forbid(unsafe_code)]

mod schedule;
mod target;

use std::fmt::{self, Display, Formatter};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use memforge_core::{
    AddressRange, Error, IdentityMatch, MemoryAddress, Platform, ProcessIdentity, Result, Value,
};

use schedule::{Shared, Slot, State};
use target::Target;

pub const DEFAULT_INTERVAL: Duration = Duration::from_millis(100);
/// A shorter interval would keep a processor busy without a visible benefit.
pub const MIN_INTERVAL: Duration = Duration::from_millis(10);
pub const MAX_INTERVAL: Duration = Duration::from_secs(3600);
pub const MAX_ENTRIES: usize = 1000;
/// Largest value that can be frozen.
pub const MAX_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FreezeId(u64);

impl Display for FreezeId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(&self.0, f)
    }
}

/// What to freeze.
#[derive(Debug, Clone)]
pub struct FreezeRequest {
    pub process: ProcessIdentity,
    pub address: MemoryAddress,
    pub value: Value,
    /// Time between two looks at the value.
    pub interval: Duration,
    /// See [`WriteOptions::allow_shared`](memforge_memory::WriteOptions).
    pub allow_shared: bool,
}

/// A frozen value as of the latest look at it.
#[derive(Debug, Clone, PartialEq)]
pub struct FreezeEntry {
    pub id: FreezeId,
    pub process: ProcessIdentity,
    pub address: MemoryAddress,
    /// What the memory is kept at.
    pub value: Value,
    pub interval: Duration,
    /// If not, the current value is still followed, but nothing is written.
    pub enabled: bool,
    pub status: FreezeStatus,
    /// What the memory held, if it could be read.
    pub current: Option<Value>,
    /// How often the value had to be written.
    pub writes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FreezeStatus {
    /// Not looked at yet.
    Starting,
    Holding,
    /// Turned off.
    Off,
    /// The latest attempt failed for this reason. Further ones follow.
    Failed(String),
    /// The process is gone, so nothing will happen anymore.
    Exited,
}

impl Display for FreezeStatus {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Starting => f.write_str("starting"),
            Self::Holding => f.write_str("holding"),
            Self::Off => f.write_str("off"),
            Self::Failed(reason) => write!(f, "failed: {reason}"),
            Self::Exited => f.write_str("exited"),
        }
    }
}

/// Holds the entries and the thread that looks after them.
///
/// Dropping it ends the thread and waits for that. Nothing is written
/// afterwards, and the memory keeps the values it has at that moment. A change
/// to an entry does not wait, so a write that has already begun still ends.
#[derive(Default)]
pub struct Freezer {
    shared: Arc<Shared>,
    /// Started with the first entry.
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Freezer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Begins to keep a value.
    ///
    /// Fails if the process is not provably the one that was meant, or if the
    /// memory cannot be written at the moment.
    pub fn add(&self, platform: &dyn Platform, request: FreezeRequest) -> Result<FreezeId> {
        check_interval(request.interval)?;
        let bytes = request.value.to_bytes();
        if bytes.len() > MAX_BYTES {
            return Err(Error::LimitExceeded(format!(
                "at most {MAX_BYTES} bytes can be frozen as one value"
            )));
        }
        let range = AddressRange::new(request.address, bytes.len() as u64)?;
        let known = self.lock().target(&request.process);
        let target = match known {
            Some(target) => target,
            None => Arc::new(Target::new(memforge_memory::open(
                platform,
                &request.process,
            )?)),
        };
        let regions = target.memory.regions()?;
        memforge_memory::check(&regions, range, request.allow_shared)?;

        let mut state = self.lock();
        if state.slots.len() >= MAX_ENTRIES {
            return Err(Error::LimitExceeded(format!(
                "at most {MAX_ENTRIES} values can be frozen"
            )));
        }
        // Two entries for the same bytes would undo each other all the time.
        if let Some(other) = state.overlapping(&request.process, range) {
            return Err(Error::InvalidInput(format!(
                "entry {other} already freezes memory at {range}"
            )));
        }
        self.start_thread()?;
        state.last_id += 1;
        let id = FreezeId(state.last_id);
        state.slots.push(Slot {
            entry: FreezeEntry {
                id,
                process: request.process,
                address: request.address,
                value: request.value,
                interval: request.interval,
                enabled: true,
                status: FreezeStatus::Starting,
                current: None,
                writes: 0,
            },
            range,
            bytes,
            allow_shared: request.allow_shared,
            target: Some(target),
            due: Instant::now(),
            revision: 0,
        });
        drop(state);
        self.shared.changed.notify_all();
        Ok(id)
    }

    pub fn entries(&self) -> Vec<FreezeEntry> {
        let state = self.lock();
        state.slots.iter().map(|slot| slot.entry.clone()).collect()
    }

    pub fn entry(&self, id: FreezeId) -> Option<FreezeEntry> {
        let state = self.lock();
        let slot = state.slots.iter().find(|slot| slot.entry.id == id)?;
        Some(slot.entry.clone())
    }

    /// Changes what the memory is kept at. The type and the size stay.
    pub fn set_value(&self, id: FreezeId, value: Value) -> Result<()> {
        self.change(id, |slot| {
            let bytes = value.to_bytes();
            if value.data_type() != slot.entry.value.data_type() || bytes.len() != slot.bytes.len()
            {
                return Err(Error::InvalidInput(
                    "the new value must have the same type and size".into(),
                ));
            }
            slot.entry.value = value;
            slot.bytes = bytes;
            Ok(())
        })
    }

    pub fn set_interval(&self, id: FreezeId, interval: Duration) -> Result<()> {
        check_interval(interval)?;
        self.change(id, |slot| {
            slot.entry.interval = interval;
            Ok(())
        })
    }

    pub fn set_enabled(&self, id: FreezeId, enabled: bool) -> Result<()> {
        self.change(id, |slot| {
            slot.set_enabled(enabled);
            Ok(())
        })
    }

    /// Entries of processes that have exited stay as they are.
    pub fn set_all_enabled(&self, enabled: bool) {
        let mut state = self.lock();
        for slot in &mut state.slots {
            if slot.target.is_some() {
                slot.set_enabled(enabled);
                slot.touch();
            }
        }
        drop(state);
        self.shared.changed.notify_all();
    }

    /// Lets the value go. The memory keeps what it holds.
    pub fn remove(&self, id: FreezeId) -> Result<()> {
        let mut state = self.lock();
        let count = state.slots.len();
        state.slots.retain(|slot| slot.entry.id != id);
        if state.slots.len() == count {
            return Err(unknown(id));
        }
        Ok(())
    }

    /// Removes all entries, which also closes their processes.
    pub fn clear(&self) {
        self.lock().slots.clear();
    }

    fn change(&self, id: FreezeId, change: impl FnOnce(&mut Slot) -> Result<()>) -> Result<()> {
        let mut state = self.lock();
        let slot = state
            .slots
            .iter_mut()
            .find(|slot| slot.entry.id == id)
            .ok_or_else(|| unknown(id))?;
        if slot.target.is_none() {
            return Err(Error::ProcessExited(slot.entry.process.pid));
        }
        change(slot)?;
        slot.touch();
        drop(state);
        self.shared.changed.notify_all();
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.shared.lock()
    }

    fn start_thread(&self) -> Result<()> {
        let mut thread = self.thread.lock().unwrap_or_else(PoisonError::into_inner);
        if thread.is_none() {
            let shared = self.shared.clone();
            let started = std::thread::Builder::new()
                .name("memforge-freeze".into())
                .spawn(move || schedule::run(&shared))
                .map_err(|error| Error::os("start the thread that freezes values", error))?;
            *thread = Some(started);
        }
        Ok(())
    }
}

impl Drop for Freezer {
    fn drop(&mut self) {
        self.lock().stop = true;
        self.shared.changed.notify_all();
        let thread = self
            .thread
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(thread) = thread.take()
            && thread.join().is_err()
        {
            tracing::error!("the thread that freezes values has panicked");
        }
    }
}

fn unknown(id: FreezeId) -> Error {
    Error::InvalidInput(format!("there is no frozen value with the number {id}"))
}

fn check_interval(interval: Duration) -> Result<()> {
    if (MIN_INTERVAL..=MAX_INTERVAL).contains(&interval) {
        return Ok(());
    }
    Err(Error::InvalidInput(format!(
        "the interval must be from {} to {} milliseconds",
        MIN_INTERVAL.as_millis(),
        MAX_INTERVAL.as_millis()
    )))
}

impl State {
    /// The open process of another entry, if it is the same one.
    fn target(&self, process: &ProcessIdentity) -> Option<Arc<Target>> {
        self.of_process(process)
            .find_map(|slot| slot.target.clone())
    }

    fn overlapping(&self, process: &ProcessIdentity, range: AddressRange) -> Option<FreezeId> {
        self.of_process(process)
            .find(|slot| slot.range.start() < range.end() && range.start() < slot.range.end())
            .map(|slot| slot.entry.id)
    }

    fn of_process(&self, process: &ProcessIdentity) -> impl Iterator<Item = &Slot> {
        self.slots
            .iter()
            .filter(|slot| slot.entry.process.compare(process) == IdentityMatch::Same)
    }
}

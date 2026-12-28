//! Follows values in the memory of a process as they change.
//!
//! A [`Monitor`] looks at any number of places with a single thread. It only
//! reads. Asking it for the values never waits for the process.

#![forbid(unsafe_code)]

mod schedule;

use std::collections::VecDeque;
use std::fmt::{self, Display, Formatter};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use memforge_core::{
    AddressRange, Error, MemoryAddress, MemoryDataType, ProcessMemory, Result, Value,
};

use schedule::{Shared, Slot, State};

pub const DEFAULT_INTERVAL: Duration = Duration::from_millis(250);
/// A shorter interval would keep a processor busy, and a value that changes
/// faster cannot be followed by a person anyway.
pub const MIN_INTERVAL: Duration = Duration::from_millis(10);
pub const MAX_INTERVAL: Duration = Duration::from_secs(3600);
pub const MAX_WATCHES: usize = 1000;
/// Longest byte array that can be watched.
pub const MAX_BYTES: usize = 256;
/// Changes that are remembered for each place.
pub const MAX_HISTORY: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WatchId(u64);

impl Display for WatchId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(&self.0, f)
    }
}

/// What to watch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchRequest {
    pub address: MemoryAddress,
    pub data_type: MemoryDataType,
    /// Size in bytes, which has to be the one of the type if that has one.
    pub len: usize,
    /// Chosen by the user, can be empty.
    pub name: String,
    /// Watches with the same group belong together. Can be empty.
    pub group: String,
    /// Time between two looks at the value.
    pub interval: Duration,
}

/// A watched value as of the latest look at it.
///
/// Changes that are undone between two looks are not noticed.
#[derive(Debug, Clone, PartialEq)]
pub struct Watch {
    pub id: WatchId,
    pub address: MemoryAddress,
    pub data_type: MemoryDataType,
    pub name: String,
    pub group: String,
    pub interval: Duration,
    pub status: WatchStatus,
    /// `None` while it cannot be read.
    pub current: Option<Value>,
    /// What it was before the latest change.
    pub previous: Option<Value>,
    pub changes: u64,
    /// When the latest change was noticed.
    pub changed: Option<SystemTime>,
    /// When the value was last read.
    pub updated: Option<SystemTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchStatus {
    /// Not looked at yet.
    Starting,
    Watching,
    /// The memory cannot be read at the moment. Further attempts follow.
    Unreadable,
    /// The latest attempt failed for this reason. Further ones follow.
    Failed(String),
    /// The process is gone, so nothing will happen anymore.
    Exited,
}

impl Display for WatchStatus {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Starting => f.write_str("starting"),
            Self::Watching => f.write_str("watching"),
            Self::Unreadable => f.write_str("unreadable"),
            Self::Failed(reason) => write!(f, "failed: {reason}"),
            Self::Exited => f.write_str("exited"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// Counts from 1 for each watch.
    pub number: u64,
    pub time: SystemTime,
    pub old: Value,
    pub new: Value,
}

/// Holds the watches and the thread that looks at the memory.
///
/// Dropping it ends the thread and waits for that.
#[derive(Default)]
pub struct Monitor {
    shared: Arc<Shared>,
    /// Started with the first watch.
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Monitor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Begins to follow a value. The memory does not have to be readable yet.
    pub fn add(&self, memory: Arc<dyn ProcessMemory>, request: WatchRequest) -> Result<WatchId> {
        check_interval(request.interval)?;
        check_len(request.data_type, request.len)?;
        // Fails if the value would leave the address space.
        AddressRange::new(request.address, request.len as u64)?;
        let mut state = self.lock();
        if state.slots.len() >= MAX_WATCHES {
            return Err(Error::LimitExceeded(format!(
                "at most {MAX_WATCHES} values can be watched"
            )));
        }
        self.start_thread()?;
        state.last_id += 1;
        let id = WatchId(state.last_id);
        state.slots.push(Slot {
            watch: Watch {
                id,
                address: request.address,
                data_type: request.data_type,
                name: request.name,
                group: request.group,
                interval: request.interval,
                status: WatchStatus::Starting,
                current: None,
                previous: None,
                changes: 0,
                changed: None,
                updated: None,
            },
            len: request.len,
            bytes: None,
            history: VecDeque::new(),
            memory: Some(memory),
            due: Instant::now(),
        });
        drop(state);
        self.shared.changed.notify_all();
        Ok(id)
    }

    /// All watches, with the ones of a group next to each other and those
    /// without a group first.
    pub fn watches(&self) -> Vec<Watch> {
        let state = self.lock();
        let mut watches: Vec<Watch> = state.slots.iter().map(|slot| slot.watch.clone()).collect();
        drop(state);
        watches.sort_by(|a, b| (&a.group, a.id).cmp(&(&b.group, b.id)));
        watches
    }

    pub fn watch(&self, id: WatchId) -> Option<Watch> {
        let state = self.lock();
        let slot = state.slots.iter().find(|slot| slot.watch.id == id)?;
        Some(slot.watch.clone())
    }

    /// The latest changes after the one with this number, the oldest one first.
    /// There can be a gap if there were more than [`MAX_HISTORY`].
    pub fn changes_after(&self, id: WatchId, number: u64) -> Vec<Change> {
        let state = self.lock();
        let slot = state.slots.iter().find(|slot| slot.watch.id == id);
        slot.into_iter()
            .flat_map(|slot| &slot.history)
            .filter(|change| change.number > number)
            .cloned()
            .collect()
    }

    pub fn set_interval(&self, id: WatchId, interval: Duration) -> Result<()> {
        check_interval(interval)?;
        self.change(id, |slot| {
            slot.watch.interval = interval;
            slot.due = Instant::now();
        })
    }

    pub fn set_name(&self, id: WatchId, name: String) -> Result<()> {
        self.change(id, |slot| slot.watch.name = name)
    }

    pub fn set_group(&self, id: WatchId, group: String) -> Result<()> {
        self.change(id, |slot| slot.watch.group = group)
    }

    pub fn remove(&self, id: WatchId) -> Result<()> {
        let mut state = self.lock();
        let count = state.slots.len();
        state.slots.retain(|slot| slot.watch.id != id);
        if state.slots.len() == count {
            return Err(unknown(id));
        }
        Ok(())
    }

    /// Removes all watches, which also lets go of their processes.
    pub fn clear(&self) {
        self.lock().slots.clear();
    }

    fn change(&self, id: WatchId, change: impl FnOnce(&mut Slot)) -> Result<()> {
        let mut state = self.lock();
        let slot = state.slots.iter_mut().find(|slot| slot.watch.id == id);
        change(slot.ok_or_else(|| unknown(id))?);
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
                .name("memforge-monitor".into())
                .spawn(move || schedule::run(&shared))
                .map_err(|error| Error::os("start the thread that watches values", error))?;
            *thread = Some(started);
        }
        Ok(())
    }
}

impl Drop for Monitor {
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
            tracing::error!("the thread that watches values has panicked");
        }
    }
}

fn unknown(id: WatchId) -> Error {
    Error::InvalidInput(format!("there is no watched value with the number {id}"))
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

fn check_len(data_type: MemoryDataType, len: usize) -> Result<()> {
    let fits = match data_type.width() {
        Some(width) => len == width,
        None => (1..=MAX_BYTES).contains(&len),
    };
    if fits {
        return Ok(());
    }
    Err(Error::InvalidInput(match data_type.width() {
        Some(width) => format!("a value of the type {data_type} has {width} bytes"),
        None => format!("from 1 to {MAX_BYTES} bytes can be watched as one value"),
    }))
}

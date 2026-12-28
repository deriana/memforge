//! Decides when to look at which value and records what was seen.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Instant, SystemTime};

use memforge_core::{Error, MemoryAddress, ProcessMemory, Value};

use crate::{Change, MAX_HISTORY, Watch, WatchId, WatchStatus};

#[derive(Default)]
pub(crate) struct Shared {
    state: Mutex<State>,
    /// Signalled when the thread may have to do something else than planned.
    pub changed: Condvar,
}

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub slots: Vec<Slot>,
    pub last_id: u64,
    pub stop: bool,
}

pub(crate) struct Slot {
    pub watch: Watch,
    pub len: usize,
    /// The value when it could last be read. Comparing bytes also works for
    /// floating point numbers that are not a number.
    pub bytes: Option<Vec<u8>>,
    pub history: VecDeque<Change>,
    /// `None` once the process has exited.
    pub memory: Option<Arc<dyn ProcessMemory>>,
    pub due: Instant,
}

/// One look at a value, without the lock.
struct Job {
    id: WatchId,
    memory: Arc<dyn ProcessMemory>,
    address: MemoryAddress,
    len: usize,
}

struct Outcome {
    time: SystemTime,
    result: Result<Vec<u8>, WatchStatus>,
}

impl Job {
    fn run(&self) -> Outcome {
        let mut bytes = vec![0; self.len];
        let result = match self.memory.read(self.address, &mut bytes) {
            Ok(count) if count == bytes.len() => Ok(bytes),
            Ok(_) | Err(Error::Unreadable(_)) => Err(WatchStatus::Unreadable),
            Err(Error::ProcessExited(_)) => Err(WatchStatus::Exited),
            Err(error) => Err(WatchStatus::Failed(error.to_string())),
        };
        Outcome {
            time: SystemTime::now(),
            result,
        }
    }
}

impl Slot {
    fn finish(&mut self, outcome: Outcome) {
        // Counted from now on, so that a slow process does not cause a backlog.
        self.due = Instant::now() + self.watch.interval;
        let watch = &mut self.watch;
        let bytes = match outcome.result {
            Ok(bytes) => bytes,
            Err(status) => {
                if status == WatchStatus::Exited {
                    self.memory = None;
                }
                watch.status = status;
                watch.current = None;
                return;
            }
        };
        watch.status = WatchStatus::Watching;
        watch.updated = Some(outcome.time);
        watch.current = Value::decode(watch.data_type, &bytes);
        let old = self.bytes.replace(bytes);
        let Some(old) = old.filter(|old| Some(old) != self.bytes.as_ref()) else {
            return;
        };
        let old = Value::decode(watch.data_type, &old);
        watch.changes += 1;
        watch.changed = Some(outcome.time);
        watch.previous.clone_from(&old);
        if let (Some(old), Some(new)) = (old, watch.current.clone()) {
            if self.history.len() == MAX_HISTORY {
                self.history.pop_front();
            }
            self.history.push_back(Change {
                number: watch.changes,
                time: outcome.time,
                old,
                new,
            });
        }
    }
}

/// Looks at all values that are due, until the owner says stop.
pub(crate) fn run(shared: &Shared) {
    let mut state = shared.lock();
    while !state.stop {
        let live = state.slots.iter().filter(|slot| slot.memory.is_some());
        let Some(next) = live.map(|slot| slot.due).min() else {
            state = shared
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        let now = Instant::now();
        if next > now {
            state = shared
                .changed
                .wait_timeout(state, next - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
            continue;
        }
        let due = state.slots.iter().filter(|slot| slot.due <= now);
        let jobs: Vec<Job> = due
            .filter_map(|slot| {
                Some(Job {
                    id: slot.watch.id,
                    memory: slot.memory.clone()?,
                    address: slot.watch.address,
                    len: slot.len,
                })
            })
            .collect();
        // Whoever looks at the watches must not have to wait for the process.
        drop(state);
        let mut outcomes: HashMap<WatchId, Outcome> =
            jobs.iter().map(|job| (job.id, job.run())).collect();
        drop(jobs);
        state = shared.lock();
        // Some may have been removed in the meantime.
        for slot in &mut state.slots {
            if let Some(outcome) = outcomes.remove(&slot.watch.id) {
                slot.finish(outcome);
            }
        }
    }
}

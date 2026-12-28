//! Decides which entry is next and records what came of it.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use memforge_core::{AddressRange, Value};

use crate::target::{Job, Outcome, Target};
use crate::{FreezeEntry, FreezeId, FreezeStatus};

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
    pub entry: FreezeEntry,
    pub range: AddressRange,
    /// The value as it is stored in memory.
    pub bytes: Vec<u8>,
    pub allow_shared: bool,
    /// `None` once the process has exited.
    pub target: Option<Arc<Target>>,
    pub due: Instant,
    /// Rises with every change by the user.
    pub revision: u64,
}

impl Slot {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.entry.enabled = enabled;
        self.entry.status = if enabled {
            FreezeStatus::Starting
        } else {
            FreezeStatus::Off
        };
    }

    /// Makes a change by the user count at once.
    pub fn touch(&mut self) {
        self.revision += 1;
        self.due = Instant::now();
    }

    fn finish(&mut self, revision: u64, outcome: Outcome) {
        self.entry.writes += u64::from(outcome.written);
        if outcome.status == FreezeStatus::Exited {
            self.target = None;
        } else if self.revision != revision {
            // The outcome is about a value or setting that is out of date, and
            // the entry is already due again.
            return;
        }
        self.entry.status = outcome.status;
        let data_type = self.entry.value.data_type();
        self.entry.current = outcome
            .current
            .and_then(|bytes| Value::decode(data_type, &bytes));
        // Counted from now on, so that a slow process does not cause a backlog.
        self.due = Instant::now() + self.entry.interval;
    }
}

impl State {
    /// The entry that has been waiting for the longest time, or will be next.
    fn next(&self) -> Option<(FreezeId, &Slot, &Arc<Target>)> {
        self.slots
            .iter()
            .filter_map(|slot| Some((slot.entry.id, slot, slot.target.as_ref()?)))
            .min_by_key(|(_, slot, _)| slot.due)
    }
}

/// Looks at one entry after the other until the owner says stop. As there is
/// only this one thread, writes never overlap.
pub(crate) fn run(shared: &Shared) {
    let mut state = shared.lock();
    while !state.stop {
        let Some((id, slot, target)) = state.next() else {
            state = shared
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        let wait = slot.due.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            state = shared
                .changed
                .wait_timeout(state, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
            continue;
        }
        let revision = slot.revision;
        let job = Job {
            target: target.clone(),
            range: slot.range,
            bytes: slot.bytes.clone(),
            allow_shared: slot.allow_shared,
            enabled: slot.entry.enabled,
        };
        // Whoever looks at the entries must not have to wait for the process.
        drop(state);
        let outcome = job.run();
        drop(job);
        state = shared.lock();
        // It may have been removed in the meantime.
        if let Some(slot) = state.slots.iter_mut().find(|slot| slot.entry.id == id) {
            slot.finish(revision, outcome);
        }
    }
}

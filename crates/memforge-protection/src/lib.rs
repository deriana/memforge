//! Changes the protection of memory and restores it afterwards.
//!
//! A [`Protector`] first makes a [`Plan`], which the user can agree to, and
//! remembers what it changed. It never makes memory executable and never makes
//! executable memory writable, so it is of no use for injecting code.

#![forbid(unsafe_code)]

use std::fmt::{self, Display, Formatter};
use std::sync::{Mutex, MutexGuard, PoisonError};

use memforge_core::{
    AddressRange, Error, IdentityMatch, MemoryAddress, MemoryPermissions, MemoryRegion,
    MemoryState, Platform, ProcessIdentity, ProcessInfo, ProtectableMemory, Result,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChangeId(u64);

impl Display for ChangeId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(&self.0, f)
    }
}

/// Neighbouring memory that has the same protection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub range: AddressRange,
    /// The protection before the change.
    pub before: MemoryPermissions,
}

/// A change that is possible at the moment, but has not been made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Whole pages, as an operating system cannot protect less than that. It
    /// can therefore be larger than what was asked for.
    pub range: AddressRange,
    pub requested: MemoryPermissions,
    /// What will change. Memory that already has the protection is left out.
    pub parts: Vec<Part>,
    allow_shared: bool,
}

/// A change that has not been restored yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub id: ChangeId,
    pub range: AddressRange,
    pub protection: MemoryPermissions,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Restored {
    pub parts: Vec<Part>,
    /// Memory that the process has released or protected differently in the
    /// meantime. It was left alone.
    pub skipped: Vec<AddressRange>,
}

/// Changes the protection of memory in one process.
///
/// Dropping it restores what is still changed, unless [`keep`](Self::keep) was
/// called. That cannot happen if MemForge is killed.
pub struct Protector {
    memory: Box<dyn ProtectableMemory>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    changes: Vec<Change>,
    last_id: u64,
}

impl Protector {
    /// Opens the process that `expected` describes.
    ///
    /// Fails if its pid belongs to another process by now, or if that cannot be
    /// ruled out.
    pub fn open(platform: &dyn Platform, expected: &ProcessIdentity) -> Result<Self> {
        let memory = platform.attach_protectable(expected.pid)?;
        let actual = memory.process().identity();
        if expected.compare(&actual) != IdentityMatch::Same {
            return Err(Error::ProcessMismatch {
                expected: expected.clone(),
                actual,
            });
        }
        Ok(Self {
            memory,
            state: Mutex::default(),
        })
    }

    pub fn process(&self) -> &ProcessInfo {
        self.memory.process()
    }

    pub fn regions(&self) -> Result<Vec<MemoryRegion>> {
        self.memory.regions()
    }

    /// Finds out what a change would do, without making it.
    ///
    /// `allow_shared` permits making shared memory writable, although other
    /// processes or a file could then be affected.
    pub fn plan(
        &self,
        range: AddressRange,
        requested: MemoryPermissions,
        allow_shared: bool,
    ) -> Result<Plan> {
        self.plan_with(&self.lock(), range, requested, allow_shared)
    }

    fn plan_with(
        &self,
        state: &State,
        range: AddressRange,
        requested: MemoryPermissions,
        allow_shared: bool,
    ) -> Result<Plan> {
        if requested.write && !requested.read {
            return Err(refused(
                range,
                "memory cannot be made writable without being readable",
            ));
        }
        let range = whole_pages(range, self.memory.page_size())?;
        // Otherwise it would not be clear what to restore. It also prevents
        // that code is made writable in two steps.
        let earlier = state
            .changes
            .iter()
            .find(|change| change.range.intersection(range).is_some());
        if let Some(change) = earlier {
            return Err(refused(
                range,
                &format!("restore change {} of the same memory first", change.id),
            ));
        }
        let mut parts = Vec::new();
        for (range, region) in covering(&self.memory.regions()?, range)? {
            check(region, range, requested, allow_shared)?;
            if region.permissions != requested {
                parts.push(Part {
                    range,
                    before: region.permissions,
                });
            }
        }
        if parts.is_empty() {
            return Err(refused(range, "it already has this protection"));
        }
        Ok(Plan {
            range,
            requested,
            parts,
            allow_shared,
        })
    }

    /// Makes a planned change, completely or not at all.
    pub fn apply(&self, plan: &Plan) -> Result<ChangeId> {
        let mut state = self.lock();
        let current = self.plan_with(&state, plan.range, plan.requested, plan.allow_shared)?;
        if current != *plan {
            return Err(refused(
                plan.range,
                "its protection has changed since the plan was made",
            ));
        }
        state.last_id += 1;
        let id = ChangeId(state.last_id);
        let mut change = Change {
            id,
            range: plan.range,
            protection: plan.requested,
            parts: Vec::new(),
        };
        let mut result = Ok(());
        for part in &plan.parts {
            result = self.memory.protect(part.range, plan.requested);
            if result.is_err() {
                break;
            }
            change.parts.push(part.clone());
        }
        if result.is_ok() {
            result = self.memory.regions().and_then(|regions| {
                if holds(&regions, plan.range, plan.requested) {
                    return Ok(());
                }
                Err(refused(
                    plan.range,
                    "the system or the process has set another one instead",
                ))
            });
        }
        if let Err(error) = result {
            // Only what cannot be undone now stays on the list.
            change
                .parts
                .retain(|part| self.memory.protect(part.range, part.before).is_err());
            if !change.parts.is_empty() && !is_exit(&error) {
                state.changes.push(change);
            }
            return Err(error);
        }
        tracing::info!(
            pid = self.process().pid.get(),
            range = %plan.range,
            protection = %plan.requested,
            "changed the protection of memory"
        );
        state.changes.push(change);
        Ok(id)
    }

    /// The changes that can be restored, the oldest one first.
    pub fn changes(&self) -> Vec<Change> {
        self.lock().changes.clone()
    }

    /// Takes one change back.
    pub fn restore(&self, id: ChangeId) -> Result<Restored> {
        let mut state = self.lock();
        if !state.changes.iter().any(|change| change.id == id) {
            return Err(Error::InvalidInput(format!(
                "there is no change of the protection with the number {id}"
            )));
        }
        self.restore_where(&mut state, |change| change.id == id)
    }

    /// Takes all changes back. If some of that fails, the rest is still
    /// restored, and what failed stays on the list.
    pub fn restore_all(&self) -> Result<Restored> {
        self.restore_where(&mut self.lock(), |_| true)
    }

    /// Leaves all changes as they are and forgets what was there before.
    pub fn keep(&self) {
        self.lock().changes.clear();
    }

    fn restore_where(
        &self,
        state: &mut State,
        selected: impl Fn(&Change) -> bool,
    ) -> Result<Restored> {
        let mut restored = Restored::default();
        if state.changes.is_empty() {
            return Ok(restored);
        }
        let regions = self.memory.regions();
        if regions.as_ref().is_err_and(is_exit) {
            // There is nothing left that could be restored.
            state.changes.clear();
        }
        let regions = regions?;
        let mut failure = None;
        for change in state.changes.iter_mut().filter(|change| selected(change)) {
            let protection = change.protection;
            change.parts.retain(|part| {
                if !holds(&regions, part.range, protection) {
                    restored.skipped.push(part.range);
                    return false;
                }
                match self.memory.protect(part.range, part.before) {
                    Ok(()) => {
                        restored.parts.push(part.clone());
                        false
                    }
                    Err(error) => {
                        failure = Some(error);
                        true
                    }
                }
            });
        }
        state.changes.retain(|change| !change.parts.is_empty());
        failure.map_or(Ok(restored), Err)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Protector {
    fn drop(&mut self) {
        match self.restore_all() {
            Ok(_) | Err(Error::ProcessExited(_)) => {}
            Err(error) => tracing::warn!(%error, "the protection of memory was not restored"),
        }
    }
}

fn is_exit(error: &Error) -> bool {
    matches!(error, Error::ProcessExited(_))
}

fn refused(range: AddressRange, reason: &str) -> Error {
    Error::ProtectionUnchanged {
        range,
        reason: reason.into(),
    }
}

fn check(
    region: &MemoryRegion,
    range: AddressRange,
    requested: MemoryPermissions,
    allow_shared: bool,
) -> Result<()> {
    let current = region.permissions;
    let reason = if region.state != MemoryState::Committed {
        "a part of it is only reserved"
    } else if region.guarded {
        "a part of it is a guard page, which the process needs to notice an overflow"
    } else if requested.execute && !current.execute {
        "MemForge does not make memory executable"
    } else if requested.write && !current.write && current.execute {
        "MemForge does not make program code writable"
    } else if requested.write && !current.write && region.shared == Some(true) && !allow_shared {
        "it is shared, so writing to it could reach other processes or a file; \
         this has to be allowed explicitly"
    } else {
        return Ok(());
    };
    Err(refused(range, reason))
}

fn whole_pages(range: AddressRange, page_size: u64) -> Result<AddressRange> {
    let start = range.start().get() / page_size * page_size;
    let end = range.end().align_up(page_size).ok_or_else(|| {
        Error::InvalidInput(format!("{range} reaches the end of the address space"))
    })?;
    AddressRange::new(MemoryAddress::new(start), end.get() - start)
}

/// Splits `range` at the borders of the regions. Fails if there is a hole.
fn covering(
    regions: &[MemoryRegion],
    range: AddressRange,
) -> Result<Vec<(AddressRange, &MemoryRegion)>> {
    let mut parts = Vec::new();
    let mut next = range.start();
    while next < range.end() {
        let part = regions
            .iter()
            .find(|region| region.range.contains(next))
            .and_then(|region| Some((region.range.intersection(range)?, region)));
        let Some((part, region)) = part else {
            return Err(refused(range, "a part of it is not mapped"));
        };
        parts.push((part, region));
        next = part.end();
    }
    Ok(parts)
}

/// Whether all of `range` has this protection.
fn holds(regions: &[MemoryRegion], range: AddressRange, protection: MemoryPermissions) -> bool {
    covering(regions, range).is_ok_and(|parts| {
        parts
            .iter()
            .all(|(_, region)| region.permissions == protection)
    })
}

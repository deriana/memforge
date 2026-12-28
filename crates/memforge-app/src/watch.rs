//! Following a process over time.

use memforge_core::{
    Error, IdentityMatch, MemoryRegion, Platform, ProcessId, ProcessIdentity, ProcessInfo,
    ProcessMemory, RegionChanges, Result,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    Exited,
    /// The program runs again after it had exited, under a new identity.
    Restarted(ProcessInfo),
    /// The name, path, owner or architecture changed, for instance because the
    /// process replaced its program.
    MetadataChanged {
        before: ProcessInfo,
        after: ProcessInfo,
    },
    RegionsChanged(RegionChanges),
}

/// Compares a process with its earlier state each time it is asked to.
pub struct Watcher {
    process: ProcessInfo,
    running: bool,
    target: Option<Target>,
    access_error: Option<Error>,
    /// Other instances of the program from before. They are not a restart.
    others: Vec<ProcessIdentity>,
}

struct Target {
    memory: Box<dyn ProcessMemory>,
    regions: Vec<MemoryRegion>,
}

impl Watcher {
    /// Starts to watch a running process. If it cannot be attached to, changes
    /// of its memory layout are not reported, see
    /// [`access_error`](Self::access_error).
    pub fn new(platform: &dyn Platform, pid: ProcessId) -> Result<Self> {
        let process = platform.process(pid)?;
        let mut watcher = Self {
            others: Vec::new(),
            process,
            running: true,
            target: None,
            access_error: None,
        };
        watcher.others = watcher
            .instances(platform)?
            .iter()
            .map(ProcessInfo::identity)
            .collect();
        watcher.attach(platform);
        Ok(watcher)
    }

    pub fn process(&self) -> &ProcessInfo {
        &self.process
    }

    /// The memory regions as of the latest check, if they are being watched.
    pub fn regions(&self) -> Option<&[MemoryRegion]> {
        self.target.as_ref().map(|target| target.regions.as_slice())
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Why the memory layout is not being watched.
    pub fn access_error(&self) -> Option<&Error> {
        self.access_error.as_ref()
    }

    /// Reports what happened since the last call.
    pub fn poll(&mut self, platform: &dyn Platform) -> Result<Vec<WatchEvent>> {
        if !self.running {
            let restarted = self.instances(platform)?.into_iter().find(|process| {
                let identity = process.identity();
                self.others
                    .iter()
                    .all(|other| other.compare(&identity) == IdentityMatch::Different)
            });
            let Some(process) = restarted else {
                return Ok(Vec::new());
            };
            self.process = process.clone();
            self.running = true;
            self.attach(platform);
            return Ok(vec![WatchEvent::Restarted(process)]);
        }

        let current = match platform.process(self.process.pid) {
            Ok(current) => current,
            Err(Error::ProcessNotFound(_) | Error::ProcessExited(_)) => {
                return Ok(self.exited());
            }
            Err(error) => return Err(error),
        };
        // The pid may already belong to another process.
        if self.process.identity().compare(&current.identity()) == IdentityMatch::Different {
            return Ok(self.exited());
        }
        let mut events = Vec::new();
        if let Some(target) = &mut self.target {
            match target.memory.regions() {
                Ok(regions) => {
                    let changes = RegionChanges::between(&target.regions, &regions);
                    if !changes.is_empty() {
                        events.push(WatchEvent::RegionsChanged(changes));
                    }
                    target.regions = regions;
                }
                Err(Error::ProcessExited(_)) => return Ok(self.exited()),
                Err(error) => return Err(error),
            }
        }
        if current != self.process {
            let before = std::mem::replace(&mut self.process, current.clone());
            events.push(WatchEvent::MetadataChanged {
                before,
                after: current,
            });
        }
        Ok(events)
    }

    fn exited(&mut self) -> Vec<WatchEvent> {
        self.running = false;
        self.target = None;
        self.others.push(self.process.identity());
        vec![WatchEvent::Exited]
    }

    fn attach(&mut self, platform: &dyn Platform) {
        let attached = platform.attach(self.process.pid).and_then(|memory| {
            let regions = memory.regions()?;
            Ok(Target { memory, regions })
        });
        (self.target, self.access_error) = match attached {
            Ok(target) => (Some(target), None),
            Err(error) => (None, Some(error)),
        };
    }

    /// Running instances of the same program, apart from the process itself.
    fn instances(&self, platform: &dyn Platform) -> Result<Vec<ProcessInfo>> {
        let own = self.process.identity();
        let mut processes = platform.processes()?;
        processes.retain(|process| {
            let same_program = match (&process.path, &self.process.path) {
                (Some(a), Some(b)) => a == b,
                _ => process.name == self.process.name,
            };
            same_program && own.compare(&process.identity()) == IdentityMatch::Different
        });
        Ok(processes)
    }
}

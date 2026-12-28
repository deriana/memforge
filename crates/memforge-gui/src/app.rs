//! What the window works on, without how it looks.

use std::cmp::Reverse;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use memforge_app::SavedValue;
use memforge_core::{
    CancellationToken, Control, Error, IdentityMatch, MemoryAddress, MemoryDataType, Platform,
    ProcessId, ProcessIdentity, ProcessInfo, ProcessMemory, Progress, RegionFilter, Result, Value,
};
use memforge_freeze::{DEFAULT_INTERVAL, FreezeEntry, FreezeRequest, Freezer};
use memforge_memory::{Verification, WriteOptions};
use memforge_monitor::{Monitor, Watch, WatchId, WatchRequest};
use memforge_scanner::{Comparison, ScanOptions, ScanQuery, ScanSession};

use crate::saved::{Follower, NewPath, Saved};

/// Matches that are listed and followed. Nobody looks through more.
pub const MAX_SHOWN: usize = 100;

/// With this many matches or fewer, trying them one by one is reasonable.
pub const FEW: u64 = 10;

const LIST_INTERVAL: Duration = Duration::from_secs(2);
const CHECK_INTERVAL: Duration = Duration::from_secs(1);
const LIVE_INTERVAL: Duration = Duration::from_millis(200);

/// Makes the window draw itself again, from any thread.
pub type Repaint = Arc<dyn Fn() + Send + Sync>;

/// What a search looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Search {
    /// The number that was typed in.
    Number,
    /// Any number, because it is not known.
    Unknown,
    Increased,
    Decreased,
    Changed,
    Unchanged,
}

/// A field that should get the focus, so that nobody has to click into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Number,
    NewValue,
    /// The name of a value that is saved.
    Name,
}

pub struct Message {
    pub text: String,
    pub is_error: bool,
}

pub struct Target {
    pub process: ProcessInfo,
    pub(crate) memory: Arc<dyn ProcessMemory>,
    running: Arc<AtomicBool>,
    pub(crate) follower: Arc<Follower>,
}

impl Target {
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }
}

/// One listed match.
pub struct Match {
    pub address: MemoryAddress,
    /// What the scan found.
    pub value: Value,
    watch: Option<WatchId>,
}

/// The latest change, which can be taken back.
pub struct Change {
    pub address: MemoryAddress,
    pub old: Value,
    pub new: Value,
}

pub(crate) enum Outcome {
    Attached(Result<Arc<dyn ProcessMemory>>),
    Scanned(Option<Box<ScanSession>>, Result<()>),
    Remembered(Result<SavedValue>),
}

/// The work on another thread. There is at most one, so its result always fits.
pub struct Job {
    pub label: &'static str,
    token: CancellationToken,
    progress: Arc<Mutex<Option<Progress>>>,
    outcome: Receiver<Outcome>,
}

impl Job {
    pub fn progress(&self) -> Option<Progress> {
        *self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn cancel(&self) {
        self.token.cancel();
    }
}

pub struct App {
    platform: Arc<dyn Platform>,
    repaint: Repaint,

    /// The newest ones first.
    pub processes: Vec<ProcessInfo>,
    listing: Option<Receiver<Result<Vec<ProcessInfo>>>>,
    listed: Option<Instant>,
    pub filter: String,
    /// Also list processes that the system does not let us look into.
    pub show_all: bool,

    pub target: Option<Target>,
    pub job: Option<Job>,
    pub message: Option<Message>,
    /// Cleared once the field has it.
    pub focus: Option<Focus>,

    pub data_type: MemoryDataType,
    pub number: String,
    pub session: Option<Box<ScanSession>>,
    pub matches: Vec<Match>,
    monitor: Monitor,

    pub selected: Option<MemoryAddress>,
    pub new_value: String,
    pub change: Option<Change>,
    freezer: Freezer,

    /// Where saved values are kept, if the system has a place for them.
    pub(crate) folder: Option<PathBuf>,
    pub saved: Vec<Saved>,
    /// The name for the selected match, while it is typed in.
    pub naming: Option<String>,
    pub adding: Option<NewPath>,
    /// The saved value that a second click removes.
    pub forgetting: Option<usize>,
}

impl App {
    pub fn new(platform: Arc<dyn Platform>, repaint: Repaint, folder: Option<PathBuf>) -> Self {
        Self {
            platform,
            repaint,
            processes: Vec::new(),
            listing: None,
            listed: None,
            filter: String::new(),
            show_all: false,
            target: None,
            job: None,
            message: None,
            focus: None,
            data_type: MemoryDataType::I32,
            number: String::new(),
            session: None,
            matches: Vec::new(),
            monitor: Monitor::new(),
            selected: None,
            new_value: String::new(),
            change: None,
            freezer: Freezer::new(),
            folder,
            saved: Vec::new(),
            naming: None,
            adding: None,
            forgetting: None,
        }
    }

    pub(crate) fn inform(&mut self, text: impl Into<String>) {
        self.message = Some(Message {
            text: text.into(),
            is_error: false,
        });
    }

    pub(crate) fn error(&mut self, error: impl ToString) {
        self.message = Some(Message {
            text: memforge_app::printable(&error.to_string()),
            is_error: true,
        });
    }

    pub(crate) fn check<T>(&mut self, result: Result<T>) -> Option<T> {
        result.map_err(|error| self.error(error)).ok()
    }

    // Work on other threads

    /// Takes over what the threads have finished. Called for every frame.
    pub fn update(&mut self) {
        self.update_saved();
        if let Some(listing) = &self.listing {
            match listing.try_recv() {
                Ok(result) => {
                    self.listing = None;
                    if let Some(processes) = self.check(result) {
                        self.processes = processes;
                    }
                }
                Err(TryRecvError::Disconnected) => self.listing = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.target.is_none()
            && self.listing.is_none()
            && self
                .listed
                .is_none_or(|time| time.elapsed() >= LIST_INTERVAL)
        {
            self.list_processes();
        }
        let Some(job) = &self.job else {
            return;
        };
        match job.outcome.try_recv() {
            Ok(outcome) => {
                self.job = None;
                self.finish(outcome);
            }
            // The thread has panicked. A scan has lost its results by that.
            Err(TryRecvError::Disconnected) => {
                self.job = None;
                self.start_over();
                self.error("this failed because of a mistake in MemForge");
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    fn list_processes(&mut self) {
        let (sender, receiver) = channel();
        let (platform, repaint) = (self.platform.clone(), self.repaint.clone());
        self.listed = Some(Instant::now());
        self.listing = Some(receiver);
        std::thread::spawn(move || {
            let processes = platform.processes().map(|mut processes| {
                processes.sort_by_key(|process| Reverse((process.start_time, process.pid)));
                processes
            });
            let _ = sender.send(processes);
            repaint();
        });
    }

    pub(crate) fn start(
        &mut self,
        label: &'static str,
        work: impl FnOnce(&mut Control) -> Outcome + Send + 'static,
    ) {
        let (sender, outcome) = channel();
        let token = CancellationToken::new();
        let progress = Arc::new(Mutex::new(None));
        self.message = None;
        self.job = Some(Job {
            label,
            token: token.clone(),
            progress: progress.clone(),
            outcome,
        });
        let repaint = self.repaint.clone();
        std::thread::spawn(move || {
            let mut report = |news| {
                *progress.lock().unwrap_or_else(PoisonError::into_inner) = Some(news);
            };
            let outcome = work(&mut Control::new(token).with_progress(&mut report));
            // Without a receiver, the window was closed.
            let _ = sender.send(outcome);
            repaint();
        });
    }

    fn finish(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Attached(result) => {
                if let Some(memory) = self.check(result) {
                    self.attached(memory);
                }
            }
            Outcome::Remembered(result) => self.remembered(result),
            Outcome::Scanned(session, result) => {
                self.session = session;
                self.focus = Some(Focus::Number);
                match result {
                    Ok(()) => {
                        self.show_matches();
                        // If nothing was found, it is needed for another try.
                        if !self.matches.is_empty() {
                            self.number.clear();
                        }
                    }
                    Err(Error::Cancelled) if self.session.is_some() => {
                        self.inform("Stopped. The matches from before are still here.");
                    }
                    Err(Error::Cancelled) => self.inform("Stopped."),
                    Err(error) => self.error(error),
                }
            }
        }
    }

    // The program

    /// The programs that match what was typed in.
    pub fn listed_processes(&self) -> Vec<&ProcessInfo> {
        let filter = self.filter.trim().to_lowercase();
        let own = std::process::id();
        self.processes
            .iter()
            .filter(|process| {
                // The architecture is only known if there is some access.
                (self.show_all || process.architecture.is_some())
                    && process.pid.get() != own
                    && (process.name.to_lowercase().contains(&filter)
                        || process.pid.to_string() == filter)
            })
            .collect()
    }

    pub fn attach(&mut self, pid: ProcessId) {
        if self.job.is_none() {
            let platform = self.platform.clone();
            self.start("Opening the program", move |_| {
                Outcome::Attached(platform.attach(pid).map(Arc::from))
            });
        }
    }

    fn attached(&mut self, memory: Arc<dyn ProcessMemory>) {
        let process = memory.process().clone();
        let running = Arc::new(AtomicBool::new(true));
        std::thread::spawn({
            let (platform, identity) = (self.platform.clone(), process.identity());
            let (running, repaint) = (Arc::downgrade(&running), self.repaint.clone());
            move || wait_for_exit(platform.as_ref(), &identity, &running, &repaint)
        });
        let follower = Arc::new(Follower::default());
        follower.follow(memory.clone(), self.repaint.clone());
        self.start_over();
        self.target = Some(Target {
            process,
            memory,
            running,
            follower,
        });
        self.load_saved();
    }

    /// Goes back to the list of programs. Frozen values are let go.
    pub fn leave(&mut self) {
        if self.job.is_none() {
            self.start_over();
            self.freezer.clear();
            self.saved.clear();
            self.adding = None;
            self.forgetting = None;
            self.change = None;
            self.target = None;
            self.message = None;
            self.listed = None;
        }
    }

    // Searching

    /// Forgets the matches, but keeps frozen values.
    pub fn start_over(&mut self) {
        self.session = None;
        self.matches.clear();
        self.monitor.clear();
        self.selected = None;
        self.naming = None;
        self.number.clear();
        self.new_value.clear();
        self.focus = Some(Focus::Number);
    }

    /// Looks for the same number again as another type.
    pub fn retry_as(&mut self, data_type: MemoryDataType, number: String) {
        self.start_over();
        self.data_type = data_type;
        self.number = number;
        self.search(Search::Number);
    }

    pub fn search(&mut self, search: Search) {
        if self.job.is_some() {
            return;
        }
        let Some(comparison) = self.check(comparison(self.data_type, search, &self.number)) else {
            return;
        };
        let Some(target) = &self.target else {
            return;
        };
        let memory = target.memory.clone();
        let query = ScanQuery::new(self.data_type, comparison);
        let previous = self.session.take();
        self.start("Searching", move |control| {
            let memory = memory.as_ref();
            if let Some(mut session) = previous {
                // If this fails, the matches from before remain.
                let result = session.next(memory, &query.comparison, control);
                return Outcome::Scanned(Some(session), result);
            }
            // Numbers that change are always in writable memory.
            let filter = RegionFilter {
                writable: true,
                ..RegionFilter::default()
            };
            let started = memforge_app::regions(memory, &filter).and_then(|regions| {
                ScanSession::start(memory, &regions, &query, &ScanOptions::default(), control)
            });
            match started {
                Ok(session) => Outcome::Scanned(Some(Box::new(session)), Ok(())),
                Err(error) => Outcome::Scanned(None, Err(error)),
            }
        });
    }

    fn show_matches(&mut self) {
        self.monitor.clear();
        self.matches.clear();
        let (Some(session), Some(target)) = (&self.session, &self.target) else {
            return;
        };
        for found in session.results().take(MAX_SHOWN) {
            let request = WatchRequest {
                address: found.address,
                data_type: session.data_type(),
                len: found.value.to_bytes().len(),
                name: String::new(),
                group: String::new(),
                interval: LIVE_INTERVAL,
            };
            self.matches.push(Match {
                address: found.address,
                value: found.value,
                // Without it, only the live value is missing.
                watch: self.monitor.add(target.memory.clone(), request).ok(),
            });
        }
        let remains = |address| self.matches.iter().any(|found| found.address == address);
        if !self.selected.is_some_and(remains) {
            self.selected = None;
        }
        if let [only] = self.matches.as_slice() {
            self.selected = Some(only.address);
            self.focus = Some(Focus::NewValue);
        }
    }

    pub fn count(&self) -> Option<u64> {
        self.session.as_ref().map(|session| session.count())
    }

    /// What is known about a match by now.
    pub fn live(&self, found: &Match) -> Option<Watch> {
        found.watch.and_then(|id| self.monitor.watch(id))
    }

    // Changing

    pub fn frozen(&self) -> Vec<FreezeEntry> {
        self.freezer.entries()
    }

    pub(crate) fn frozen_at(
        &self,
        address: MemoryAddress,
        data_type: MemoryDataType,
    ) -> Option<FreezeEntry> {
        let mut entries = self.freezer.entries().into_iter();
        entries.find(|entry| entry.address == address && entry.value.data_type() == data_type)
    }

    /// The selected address and the value that was typed in for it.
    fn wanted(&mut self) -> Option<(MemoryAddress, Value)> {
        let address = self.selected?;
        let data_type = self.session.as_ref()?.data_type();
        if self.new_value.trim().is_empty() {
            self.error("type the new value first");
            return None;
        }
        let value = self.check(Value::parse(data_type, &self.new_value))?;
        Some((address, value))
    }

    /// Changes the selected match to what was typed in.
    pub fn change(&mut self) {
        if let Some((address, value)) = self.wanted() {
            self.write(address, value);
        }
    }

    /// Takes the latest change back.
    pub fn undo(&mut self) {
        if let Some(change) = self.change.take() {
            self.write(change.address, change.old);
            // Taking that back again would only confuse.
            self.change = None;
        }
    }

    fn identity(&self) -> Option<ProcessIdentity> {
        let target = self.target.as_ref()?;
        Some(target.process.identity())
    }

    pub(crate) fn write(&mut self, address: MemoryAddress, value: Value) {
        let Some(identity) = self.identity() else {
            return;
        };
        let data_type = value.data_type();
        // Otherwise the frozen value would be back right away.
        if let Some(entry) = self.frozen_at(address, data_type) {
            let result = self.freezer.set_value(entry.id, value.clone());
            if self.check(result).is_none() {
                return;
            }
        }
        let bytes = value.to_bytes();
        let report = memforge_memory::open(self.platform.as_ref(), &identity).and_then(|memory| {
            let options = WriteOptions {
                allow_shared: false,
                expected: None,
                ..WriteOptions::default()
            };
            memforge_memory::write(memory.as_ref(), address, &bytes, &options)
        });
        let Some(report) = self.check(report) else {
            return;
        };
        if report.verification == Verification::Confirmed {
            self.inform(format!("Changed to {value}. Look at the program."));
        } else {
            self.error(
                "The program replaced the value at once. Try another match, or freeze this one.",
            );
        }
        self.change = report
            .previous
            .and_then(|previous| Value::decode(data_type, &previous))
            .map(|old| Change {
                address,
                old,
                new: value,
            });
    }

    /// What a listed match holds now.
    fn current(&self, address: MemoryAddress) -> Option<Value> {
        let mut matches = self.matches.iter();
        let found = matches.find(|found| found.address == address)?;
        let live = self.live(found).and_then(|watch| watch.current);
        Some(live.unwrap_or_else(|| found.value.clone()))
    }

    /// Keeps a match at what it is now, or lets it go.
    pub fn toggle(&mut self, address: MemoryAddress, frozen: bool) {
        let Some(value) = self.current(address) else {
            return;
        };
        if frozen {
            self.keep(address, value);
        } else if let Some(entry) = self.frozen_at(address, value.data_type()) {
            self.unfreeze(&entry);
            self.inform("Not frozen anymore.");
        }
    }

    /// Keeps the selected match at what was typed in, or at what it is now.
    pub fn freeze(&mut self) {
        if self.new_value.trim().is_empty()
            && let Some(current) = self.selected.and_then(|address| self.current(address))
        {
            self.new_value = current.to_string();
        }
        if let Some((address, value)) = self.wanted() {
            self.keep(address, value);
        }
    }

    pub(crate) fn keep(&mut self, address: MemoryAddress, value: Value) {
        let Some(process) = self.identity() else {
            return;
        };
        let text = format!("Frozen at {value}. If the program changes it, it is put back.");
        let result = match self.frozen_at(address, value.data_type()) {
            Some(entry) => self
                .freezer
                .set_value(entry.id, value)
                .and_then(|()| self.freezer.set_enabled(entry.id, true)),
            None => {
                let request = FreezeRequest {
                    process,
                    address,
                    value,
                    interval: DEFAULT_INTERVAL,
                    allow_shared: false,
                };
                self.freezer
                    .add(self.platform.as_ref(), request)
                    .map(|_| ())
            }
        };
        if self.check(result).is_some() {
            self.inform(text);
        }
    }

    pub fn set_frozen(&mut self, entry: &FreezeEntry, enabled: bool) {
        let result = self.freezer.set_enabled(entry.id, enabled);
        self.check(result);
    }

    pub fn unfreeze(&mut self, entry: &FreezeEntry) {
        let result = self.freezer.remove(entry.id);
        self.check(result);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // A scan would otherwise go on until the program has ended.
        if let Some(job) = &self.job {
            job.cancel();
        }
    }
}

fn wait_for_exit(
    platform: &dyn Platform,
    identity: &ProcessIdentity,
    running: &Weak<AtomicBool>,
    repaint: &Repaint,
) {
    // Once nobody is interested anymore, the thread ends.
    while let Some(running) = running.upgrade() {
        let is_gone = match platform.process(identity.pid) {
            Ok(process) => identity.compare(&process.identity()) == IdentityMatch::Different,
            Err(error) => matches!(error, Error::ProcessNotFound(_) | Error::ProcessExited(_)),
        };
        if is_gone {
            running.store(false, Ordering::Relaxed);
            repaint();
            return;
        }
        drop(running);
        std::thread::sleep(CHECK_INTERVAL);
    }
}

fn comparison(data_type: MemoryDataType, search: Search, number: &str) -> Result<Comparison> {
    let number = number.trim();
    let text = match search {
        Search::Number if number.is_empty() => {
            return Err(Error::InvalidInput("type the number first".into()));
        }
        Search::Number => with_tolerance(data_type, number),
        Search::Unknown => "unknown".into(),
        Search::Increased => "increased".into(),
        Search::Decreased => "decreased".into(),
        Search::Changed => "changed".into(),
        Search::Unchanged => "unchanged".into(),
    };
    Comparison::parse(data_type, &text)
}

/// Programs round fractions before they show them, so a fraction that is shown
/// as 12.5 can be anything from 12.4 to 12.6. Other conditions stay as they are.
fn with_tolerance(data_type: MemoryDataType, number: &str) -> String {
    let digits = number.strip_prefix('-').unwrap_or(number);
    let is_plain = digits.chars().all(|c| c.is_ascii_digit() || c == '.');
    if !matches!(data_type, MemoryDataType::F32 | MemoryDataType::F64) || !is_plain {
        return number.into();
    }
    let decimals = digits.split_once('.').map_or(0, |(_, after)| after.len());
    let tolerance = match decimals {
        0 => "1".into(),
        _ => format!("0.{}1", "0".repeat(decimals - 1)),
    };
    format!("{number} +- {tolerance}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractions_are_searched_with_the_precision_that_is_shown() {
        let text = |data_type, number| with_tolerance(data_type, number);
        assert_eq!(text(MemoryDataType::F32, "128"), "128 +- 1");
        assert_eq!(text(MemoryDataType::F64, "-12.50"), "-12.50 +- 0.01");
        assert_eq!(text(MemoryDataType::F32, "1..5"), "1..5 +- 0.01");
        assert_eq!(text(MemoryDataType::F32, "> 5"), "> 5");
        assert_eq!(text(MemoryDataType::I32, "128"), "128");
    }
}

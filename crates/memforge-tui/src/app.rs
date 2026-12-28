//! State of the interface and its reaction to keys.

mod editor;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use memforge_app::{
    SnapshotFile, WatchEvent, Watcher, default_snapshot_name, format_size, list_snapshots,
    load_paths, load_results, parse_location, paths_file_name, results_file_name, save_paths,
    save_results, save_snapshot, selected_bytes,
};
use memforge_core::{
    CancellationToken, Error, IdentityMatch, MemoryAddress, MemoryRegion, Platform,
    PlatformCapabilities, ProcessFilter, ProcessId, ProcessInfo, ProcessMemory, RegionFilter,
    Result, TypeName, Value,
};
use memforge_freeze::{DEFAULT_INTERVAL, FreezeEntry, FreezeId, FreezeRequest, Freezer};
use memforge_memory::{Verification, WriteOptions};
use memforge_monitor::{Monitor, Watch, WatchRequest};
use memforge_pointer::{
    Layout, PointerPath, PointerScanOptions, Resolution, check as check_paths,
    scan as scan_pointers, targets,
};
use memforge_protection::{Part, Plan, Protector};
use memforge_scanner::{
    Comparison, MemoryDataType, ScanOptions, ScanQuery, ScanResult, ScanSession,
};
use memforge_snapshot::{
    CaptureOptions, CompareOptions, SnapshotComparison, compare, open_snapshot,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::list::Selection;
use crate::task::{Message, Task};
pub use editor::Editor;

/// Results that are listed. All of them are kept for the next scan.
const SHOWN_RESULTS: usize = 1000;

/// Choices for the limits of the pointer scan. The command line takes any number.
const POINTER_DEPTHS: [usize; 7] = [1, 2, 3, 4, 5, 6, 7];
const POINTER_OFFSETS: [u64; 7] = [256, 512, 1024, 2048, 4096, 8192, 16384];
const POINTER_LIMITS: [usize; 4] = [50_000_000, 100_000_000, 200_000_000, 400_000_000];

const WATCH_INTERVAL: Duration = Duration::from_secs(1);

/// Length of a byte array that is watched, if nothing tells it.
const WATCHED_BYTES: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Processes,
    Memory,
    Scanner,
    Freeze,
    Pointers,
    Monitor,
    Snapshots,
    Capabilities,
    Settings,
}

impl Screen {
    pub const ALL: [Self; 9] = [
        Self::Processes,
        Self::Memory,
        Self::Scanner,
        Self::Freeze,
        Self::Pointers,
        Self::Monitor,
        Self::Snapshots,
        Self::Capabilities,
        Self::Settings,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Processes => "Processes",
            Self::Memory => "Memory",
            Self::Scanner => "Scanner",
            Self::Freeze => "Freeze",
            Self::Pointers => "Pointers",
            Self::Monitor => "Monitor",
            Self::Snapshots => "Snapshots",
            Self::Capabilities => "Capabilities",
            Self::Settings => "Settings",
        }
    }

    /// For terminals where the titles do not fit.
    pub fn short_title(self) -> &'static str {
        match self {
            Self::Processes => "Process",
            Self::Scanner => "Scan",
            Self::Monitor => "Watch",
            Self::Snapshots => "Files",
            Self::Capabilities => "System",
            Self::Settings => "Setup",
            other => other.title(),
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// The text that is being typed into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    ProcessFilter,
    RegionFilter,
    Condition,
    /// What the selected result is to be changed to.
    NewValue,
    /// What the selected result is to be kept at.
    FreezeValue,
    /// The same for a value that is frozen already.
    FrozenValue,
    Interval,
    Protection,
    /// An address or a pointer path to go to.
    Place,
    /// What the value in the editor is to be changed to.
    EditedValue,
    /// What it is to be kept at.
    EditedFreeze,
    /// A place to watch, with its type if that is not the one of the scanner.
    WatchPlace,
    WatchName,
    WatchGroup,
    WatchInterval,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Pid,
    Name,
    Owner,
}

impl Sort {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pid => "pid",
            Self::Name => "name",
            Self::Owner => "owner",
        }
    }
}

pub struct Status {
    pub text: String,
    pub is_error: bool,
}

#[derive(Default)]
pub struct Processes {
    all: Vec<ProcessInfo>,
    /// The ones that match the filter, in order.
    pub shown: Vec<ProcessInfo>,
    pub filter: String,
    pub sort: Sort,
    pub selection: Selection,
    /// Whether access was allowed, for the processes where it was tried.
    pub access: HashMap<ProcessId, bool>,
}

impl Processes {
    fn update(&mut self) {
        let filter = ProcessFilter {
            text: Some(self.filter.clone()).filter(|text| !text.is_empty()),
            owner: None,
        };
        self.shown = self.all.clone();
        self.shown.retain(|process| filter.matches(process));
        match self.sort {
            Sort::Pid => self.shown.sort_by_key(|process| process.pid),
            Sort::Name => self
                .shown
                .sort_by_cached_key(|process| (process.name.to_lowercase(), process.pid)),
            Sort::Owner => self
                .shown
                .sort_by_cached_key(|process| (process.owner.clone(), process.pid)),
        }
    }
}

/// The attached process.
pub struct Target {
    pub memory: Arc<dyn ProcessMemory>,
    pub exited: bool,
    watch: CancellationToken,
}

impl Drop for Target {
    fn drop(&mut self) {
        self.watch.cancel();
    }
}

#[derive(Default)]
pub struct Memory {
    all: Vec<MemoryRegion>,
    pub shown: Vec<MemoryRegion>,
    pub text: String,
    pub filter: RegionFilter,
    pub selection: Selection,
    /// Covers the list of regions while it is open.
    pub editor: Option<Editor>,
    /// What is being typed for the editor.
    pub input: String,
    /// The protection that is being typed.
    pub protection: String,
    /// Memory whose protection is changed at the moment.
    pub changed: Vec<Part>,
}

impl Memory {
    fn update(&mut self) {
        self.filter.name = Some(self.text.clone()).filter(|text| !text.is_empty());
        self.shown = self.all.clone();
        self.shown.retain(|region| self.filter.matches(region));
    }
}

pub struct Scanner {
    pub data_type: MemoryDataType,
    pub condition: String,
    pub new_value: String,
    pub session: Option<Box<ScanSession>>,
    pub results: Vec<ScanResult>,
    pub selection: Selection,
}

#[derive(Default)]
pub struct Freeze {
    /// Values of the attached process only.
    pub engine: Arc<Freezer>,
    pub input: String,
    pub selection: Selection,
}

/// Values of the attached process that are watched.
#[derive(Default)]
pub struct Watches {
    pub engine: Monitor,
    pub input: String,
    pub selection: Selection,
}

/// Pointer paths. They are kept when the process is detached, because following
/// them in the next run of the program is what they are for.
#[derive(Default)]
pub struct Pointers {
    /// Where each path leads, if it was followed in the attached process.
    pub paths: Vec<(PointerPath, Option<Resolution>)>,
    /// The most common target.
    pub common: Option<(MemoryAddress, usize)>,
    pub truncated: bool,
    pub selection: Selection,
}

impl Pointers {
    fn forget_targets(&mut self) {
        self.common = None;
        for (_, resolution) in &mut self.paths {
            *resolution = None;
        }
    }
}

#[derive(Default)]
pub struct Snapshots {
    pub files: Vec<SnapshotFile>,
    pub selection: Selection,
    /// Whether the contents are intact, for the files that were verified.
    pub intact: HashMap<PathBuf, bool>,
    /// The snapshot that others are compared with.
    pub base: Option<PathBuf>,
    pub comparison: Option<Box<SnapshotComparison>>,
    pub changes: Selection,
}

pub struct Settings {
    pub writable_only: bool,
    pub compress: bool,
    pub watch: bool,
    pub color: bool,
    /// Limits of the pointer scan.
    pub pointer_depth: usize,
    pub pointer_offset: u64,
    pub pointers_everywhere: bool,
    /// Most pointers to remember while looking for paths.
    pub pointer_limit: usize,
    pub selection: Selection,
}

impl Settings {
    pub fn entries(&self) -> [(&'static str, String); 8] {
        let switch = |on| if on { "on" } else { "off" }.to_owned();
        [
            ("Scan only writable memory", switch(self.writable_only)),
            ("Compress snapshots", switch(self.compress)),
            ("Watch the attached process", switch(self.watch)),
            ("Use colors", switch(self.color)),
            ("Longest pointer path", self.pointer_depth.to_string()),
            ("Largest pointer offset", format_size(self.pointer_offset)),
            (
                "Find pointers in all memory",
                switch(self.pointers_everywhere),
            ),
            (
                "Most pointers in memory",
                format!("{} million", self.pointer_limit / 1_000_000),
            ),
        ]
    }

    /// Changes the selected setting to the next or the previous value.
    fn change(&mut self, back: bool) {
        let setting = match self.selection.index {
            0 => &mut self.writable_only,
            1 => &mut self.compress,
            2 => &mut self.watch,
            3 => &mut self.color,
            4 => return neighbour(&mut self.pointer_depth, &POINTER_DEPTHS, back),
            5 => return neighbour(&mut self.pointer_offset, &POINTER_OFFSETS, back),
            6 => &mut self.pointers_everywhere,
            _ => return neighbour(&mut self.pointer_limit, &POINTER_LIMITS, back),
        };
        *setting = !*setting;
    }
}

fn neighbour<T: Copy + PartialEq>(value: &mut T, choices: &[T], back: bool) {
    let current = choices.iter().position(|choice| choice == value);
    let step = if back { choices.len() - 1 } else { 1 };
    *value = choices[(current.unwrap_or(0) + step) % choices.len()];
}

/// What waits for the user to agree.
pub enum Pending {
    Snapshot(PendingSnapshot),
    Write(PendingWrite),
    Freeze(PendingWrite),
    Refreeze(FreezeId, PendingWrite),
    Protect(Plan),
    /// Replace a list of pointer paths.
    Replace(PathBuf),
    /// Replace the results of a scan.
    ReplaceResults(PathBuf),
}

pub struct PendingWrite {
    pub address: MemoryAddress,
    /// What it was when somebody last looked, if that is known.
    pub old: Option<Value>,
    pub new: Value,
}

pub struct PendingSnapshot {
    regions: Vec<MemoryRegion>,
    pub path: PathBuf,
    pub size: u64,
}

pub struct App {
    platform: Arc<dyn Platform>,
    sender: Sender<Message>,
    receiver: Receiver<Message>,
    pub quit: bool,
    pub screen: Screen,
    pub field: Option<Field>,
    pub help: bool,
    pub pending: Option<Pending>,
    pub status: Option<Status>,
    pub task: Option<Task>,
    pub target: Option<Target>,
    /// Number of the attached process, to recognise late news of another one.
    target_number: u64,
    /// Opened with the first change. Dropping it restores all of them.
    protector: Option<Arc<Protector>>,
    pub folder: PathBuf,
    pub capabilities: PlatformCapabilities,
    pub processes: Processes,
    pub memory: Memory,
    pub scanner: Scanner,
    pub freeze: Freeze,
    pub pointers: Pointers,
    pub monitor: Watches,
    /// Follows the value in the editor. It has its own monitor, so that this one
    /// is not listed.
    edited: Monitor,
    pub snapshots: Snapshots,
    pub settings: Settings,
}

impl App {
    pub fn new(platform: Arc<dyn Platform>, folder: PathBuf, color: bool) -> Self {
        let (sender, receiver) = channel();
        Self {
            capabilities: platform.capabilities(),
            platform,
            sender,
            receiver,
            quit: false,
            screen: Screen::Processes,
            field: None,
            help: false,
            pending: None,
            status: None,
            task: None,
            target: None,
            target_number: 0,
            protector: None,
            folder,
            processes: Processes::default(),
            memory: Memory::default(),
            scanner: Scanner {
                data_type: MemoryDataType::I32,
                condition: String::new(),
                new_value: String::new(),
                session: None,
                results: Vec::new(),
                selection: Selection::default(),
            },
            freeze: Freeze::default(),
            pointers: Pointers::default(),
            monitor: Watches::default(),
            edited: Monitor::new(),
            snapshots: Snapshots::default(),
            settings: Settings {
                writable_only: true,
                compress: true,
                watch: true,
                color,
                pointer_depth: PointerScanOptions::default().max_depth,
                pointer_offset: PointerScanOptions::default().max_offset,
                pointers_everywhere: false,
                pointer_limit: PointerScanOptions::default().max_pointers,
                selection: Selection::default(),
            },
        }
    }

    // Tasks

    /// Takes over what the threads have to say.
    pub fn receive(&mut self) {
        while let Ok(message) = self.receiver.try_recv() {
            self.apply(message);
        }
    }

    /// Waits for the running task to end.
    #[cfg(test)]
    pub fn wait(&mut self) {
        while self.task.is_some() {
            let message = self.receiver.recv_timeout(Duration::from_secs(20)).unwrap();
            self.apply(message);
        }
    }

    fn apply(&mut self, message: Message) {
        match message {
            Message::Progress(progress) => {
                if let Some(task) = &mut self.task {
                    task.progress = Some(progress);
                }
            }
            Message::Done(apply) => {
                self.task = None;
                match apply {
                    Ok(apply) => apply(self),
                    // The panic hook has already restored the terminal, so
                    // going on would leave it unusable.
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
            Message::Target(number, apply) if number == self.target_number => apply(self),
            Message::Target(..) => {}
        }
    }

    pub fn stop_task(&mut self) {
        if let Some(task) = self.task.take() {
            task.stop();
        }
    }

    /// Whether another task has to wait. Tells the user so.
    fn is_busy(&mut self) -> bool {
        let Some(task) = &self.task else {
            return false;
        };
        let text = format!("still {}; press Esc to cancel", task.label);
        self.error(text);
        true
    }

    fn start<T: Send + 'static>(
        &mut self,
        label: &'static str,
        work: impl FnOnce(&mut memforge_core::Control) -> T + Send + 'static,
        done: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        if !self.is_busy() {
            self.status = None;
            self.task = Some(Task::start(label, self.sender.clone(), work, done));
        }
    }

    fn inform(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            is_error: false,
        });
    }

    fn error(&mut self, text: impl ToString) {
        self.status = Some(Status {
            text: text.to_string(),
            is_error: true,
        });
    }

    /// Returns the value, or shows the error.
    fn check<T>(&mut self, result: Result<T>) -> Option<T> {
        result.map_err(|error| self.error(error)).ok()
    }

    /// The memory of the attached process. Tells the user if there is none.
    fn attached(&mut self) -> Option<Arc<dyn ProcessMemory>> {
        let memory = self.target.as_ref().map(|target| target.memory.clone());
        if memory.is_none() {
            self.error("no process is attached; choose one on the first screen");
        }
        memory
    }

    // Keys

    pub fn key(&mut self, key: KeyEvent) {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if control && key.code == KeyCode::Char('c') {
            self.quit = true;
        } else if self.pending.is_some() {
            self.answer(key.code);
        } else if let Some(field) = self.field {
            self.type_into(field, key.code);
        } else if self.help {
            self.help = false;
        } else if !control {
            self.command(key.code);
        }
    }

    fn command(&mut self, key: KeyCode) {
        let step =
            |screen: Screen, step: usize| Screen::ALL[(screen.index() + step) % Screen::ALL.len()];
        match key {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char(digit @ '1'..='9') => {
                self.open(Screen::ALL[digit as usize - '1' as usize]);
            }
            KeyCode::Tab => self.open(step(self.screen, 1)),
            KeyCode::BackTab => self.open(step(self.screen, Screen::ALL.len() - 1)),
            KeyCode::Esc => self.back(),
            _ => match self.screen {
                Screen::Processes => self.processes_key(key),
                Screen::Memory => self.memory_key(key),
                Screen::Scanner => self.scanner_key(key),
                Screen::Freeze => self.freeze_key(key),
                Screen::Pointers => self.pointers_key(key),
                Screen::Monitor => self.monitor_key(key),
                Screen::Snapshots => self.snapshots_key(key),
                Screen::Capabilities => {}
                Screen::Settings => self.settings_key(key),
            },
        }
    }

    fn open(&mut self, screen: Screen) {
        self.screen = screen;
        // Files can come and go, and listing them is quick.
        if screen == Screen::Snapshots && self.task.is_none() {
            self.refresh_snapshots();
        }
    }

    /// Cancels the task, or closes what covers the screen.
    fn back(&mut self) {
        if let Some(task) = &self.task {
            task.token.cancel();
        } else if self.screen == Screen::Memory && self.memory.editor.is_some() {
            self.close_editor();
        } else if self.screen == Screen::Snapshots && self.snapshots.comparison.is_some() {
            self.snapshots.comparison = None;
        } else {
            self.status = None;
        }
    }

    fn type_into(&mut self, field: Field, key: KeyCode) {
        let text = match field {
            Field::ProcessFilter => &mut self.processes.filter,
            Field::RegionFilter => &mut self.memory.text,
            Field::Condition => &mut self.scanner.condition,
            Field::NewValue => &mut self.scanner.new_value,
            Field::Protection => &mut self.memory.protection,
            Field::Place | Field::EditedValue | Field::EditedFreeze => &mut self.memory.input,
            Field::FreezeValue | Field::FrozenValue | Field::Interval => &mut self.freeze.input,
            Field::WatchPlace | Field::WatchName | Field::WatchGroup | Field::WatchInterval => {
                &mut self.monitor.input
            }
        };
        match key {
            KeyCode::Char(character) => text.push(character),
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Enter => {
                self.field = None;
                match field {
                    Field::Condition => self.scan(),
                    Field::NewValue => self.propose_write(),
                    Field::FreezeValue => self.propose_freeze(),
                    Field::FrozenValue => self.propose_refreeze(),
                    Field::Interval => self.set_interval(),
                    Field::Protection => self.plan_protection(),
                    Field::Place => self.go_to_place(),
                    Field::EditedValue => self.propose_edit(false),
                    Field::EditedFreeze => self.propose_edit(true),
                    Field::WatchPlace => self.watch_place(),
                    Field::WatchName | Field::WatchGroup | Field::WatchInterval => {
                        self.edit_watch(field);
                    }
                    Field::ProcessFilter | Field::RegionFilter => {}
                }
            }
            KeyCode::Esc => {
                if field != Field::Condition {
                    text.clear();
                }
                self.field = None;
            }
            _ => return,
        }
        match field {
            Field::ProcessFilter => self.processes.update(),
            Field::RegionFilter => self.memory.update(),
            _ => {}
        }
    }

    // Processes

    pub fn refresh_processes(&mut self) {
        let platform = self.platform.clone();
        self.start(
            "listing processes",
            move |_| platform.processes(),
            |app, result| {
                if let Some(processes) = app.check(result) {
                    app.processes.all = processes;
                    app.processes.access.clear();
                    app.processes.update();
                }
            },
        );
    }

    fn processes_key(&mut self, key: KeyCode) {
        let processes = &mut self.processes;
        if processes.selection.key(key, processes.shown.len()) {
            return;
        }
        match key {
            KeyCode::Char('/') => self.field = Some(Field::ProcessFilter),
            KeyCode::Char('r') => self.refresh_processes(),
            KeyCode::Char('x') => self.detach(),
            KeyCode::Char('s') => {
                processes.sort = match processes.sort {
                    Sort::Pid => Sort::Name,
                    Sort::Name => Sort::Owner,
                    Sort::Owner => Sort::Pid,
                };
                processes.update();
            }
            KeyCode::Enter => {
                let selected = processes.shown.get(processes.selection.index);
                if let Some(pid) = selected.map(|process| process.pid) {
                    self.attach(pid);
                }
            }
            _ => {}
        }
    }

    fn attach(&mut self, pid: ProcessId) {
        let platform = self.platform.clone();
        let work = move |_: &mut memforge_core::Control| {
            let memory: Arc<dyn ProcessMemory> = platform.attach(pid)?.into();
            let regions = memory.regions()?;
            Ok((memory, regions))
        };
        self.start("attaching", work, move |app, result: Result<_>| {
            app.processes.access.insert(pid, result.is_ok());
            let Some((memory, regions)) = app.check(result) else {
                return;
            };
            let name = memory.process().identity().to_string();
            app.target_number += 1;
            app.target = Some(Target {
                memory,
                exited: false,
                watch: CancellationToken::new(),
            });
            app.memory.all = regions;
            app.close_editor();
            app.memory.selection = Selection::default();
            app.memory.update();
            // Values and results of another process mean nothing here.
            app.freeze.engine.clear();
            app.monitor.engine.clear();
            let failure = app.restore_all();
            app.pointers.forget_targets();
            app.scanner.session = None;
            app.scanner.results.clear();
            app.watch_target(pid);
            app.screen = Screen::Memory;
            match failure {
                Some(error) => app.error(error),
                None => app.inform(format!("attached to {name}")),
            }
        });
    }

    fn detach(&mut self) {
        if self.is_busy() || self.attached().is_none() {
            return;
        }
        self.target = None;
        self.freeze.engine.clear();
        self.monitor.engine.clear();
        let failure = self.restore_all();
        self.pointers.forget_targets();
        // Late news about the process are now out of date.
        self.target_number += 1;
        self.close_editor();
        self.memory = Memory::default();
        self.scanner.session = None;
        self.scanner.results.clear();
        match failure {
            Some(error) => self.error(error),
            None => self.inform("detached"),
        }
    }

    /// Reports an exit or a new memory layout until another process is
    /// attached.
    fn watch_target(&mut self, pid: ProcessId) {
        let Some(target) = self.target.as_ref().filter(|_| self.settings.watch) else {
            return;
        };
        let identity = target.memory.process().identity();
        let (token, number) = (target.watch.clone(), self.target_number);
        let (platform, sender) = (self.platform.clone(), self.sender.clone());
        std::thread::spawn(move || {
            let exited = |app: &mut App| {
                if let Some(target) = &mut app.target {
                    target.exited = true;
                    app.error("the attached process has exited");
                }
            };
            let send = |apply| sender.send(Message::Target(number, apply)).is_ok();
            let watcher = Watcher::new(platform.as_ref(), pid);
            let Ok(mut watcher) = watcher else {
                send(Box::new(exited));
                return;
            };
            // The pid may already belong to another process.
            let current = watcher.process().identity();
            if identity.compare(&current) == IdentityMatch::Different {
                send(Box::new(exited));
                return;
            }
            while watcher.is_running() {
                std::thread::sleep(WATCH_INTERVAL);
                if token.is_cancelled() {
                    return;
                }
                // A failure may be temporary, so try again later.
                for event in watcher.poll(platform.as_ref()).unwrap_or_default() {
                    let sent = match event {
                        WatchEvent::Exited => send(Box::new(exited)),
                        WatchEvent::RegionsChanged(_) => watcher
                            .regions()
                            .map(<[MemoryRegion]>::to_vec)
                            .is_none_or(|regions| {
                                send(Box::new(move |app: &mut App| {
                                    app.memory.all = regions;
                                    app.memory.update();
                                }))
                            }),
                        WatchEvent::Restarted(_) | WatchEvent::MetadataChanged { .. } => true,
                    };
                    if !sent {
                        return;
                    }
                }
            }
        });
    }

    // Memory

    fn memory_key(&mut self, key: KeyCode) {
        if self.memory.editor.is_some() {
            return self.editor_key(key);
        }
        let memory = &mut self.memory;
        if memory.selection.key(key, memory.shown.len()) {
            return;
        }
        let toggle = |setting: &mut bool| *setting = !*setting;
        match key {
            KeyCode::Char('/') => self.field = Some(Field::RegionFilter),
            KeyCode::Char('c') => {
                if let Some(region) = memory.shown.get(memory.selection.index) {
                    memory.protection = region.permissions.to_string();
                    self.field = Some(Field::Protection);
                }
            }
            KeyCode::Char('u') => self.restore_selected(),
            KeyCode::Char('g') => return self.ask_for_place(),
            // Only regions with the same protection as the selected one.
            KeyCode::Char('o') => {
                let selected = memory.shown.get(memory.selection.index);
                memory.filter.permissions = match memory.filter.permissions {
                    Some(_) => None,
                    None => selected.map(|region| region.permissions),
                };
            }
            KeyCode::Char('r') => toggle(&mut memory.filter.readable),
            KeyCode::Char('w') => toggle(&mut memory.filter.writable),
            KeyCode::Char('x') => toggle(&mut memory.filter.executable),
            KeyCode::Char('p') => toggle(&mut memory.filter.private),
            KeyCode::Char('m') => toggle(&mut memory.filter.module),
            KeyCode::Enter => {
                let selected = memory.shown.get(memory.selection.index);
                if let Some(start) = selected.map(|region| region.range.start()) {
                    self.edit(start, self.scanner.data_type);
                }
            }
            _ => {}
        }
        self.memory.update();
    }

    /// Finds out what the change that was typed would do.
    fn plan_protection(&mut self) {
        let selected = self.memory.shown.get(self.memory.selection.index);
        let Some(range) = selected.map(|region| region.range) else {
            return;
        };
        let requested = self.memory.protection.trim().parse();
        let (Some(requested), Some(memory)) = (self.check(requested), self.attached()) else {
            return;
        };
        let identity = memory.process().identity();
        let (platform, opened) = (self.platform.clone(), self.protector.clone());
        let work = move |_: &mut memforge_core::Control| {
            let protector = match opened {
                Some(protector) => protector,
                None => Arc::new(Protector::open(platform.as_ref(), &identity)?),
            };
            let plan = protector.plan(range, requested, false)?;
            Ok((protector, plan))
        };
        self.start("checking the protection", work, |app, result: Result<_>| {
            if let Some((protector, plan)) = app.check(result) {
                app.protector = Some(protector);
                app.pending = Some(Pending::Protect(plan));
            }
        });
    }

    fn protect(&mut self, plan: Plan) {
        self.with_protector("changing the protection", move |protector| {
            protector.apply(&plan)?;
            Ok("changed the protection; press u to restore it".into())
        });
    }

    /// Restores the change that the selected region belongs to.
    fn restore_selected(&mut self) {
        let selected = self.memory.shown.get(self.memory.selection.index);
        let changes = self.protector.iter().flat_map(|entry| entry.changes());
        let change = selected.and_then(|region| {
            changes
                .into_iter()
                .find(|change| change.range.intersection(region.range).is_some())
        });
        let Some(change) = change else {
            self.error("the protection of this region has not been changed");
            return;
        };
        self.with_protector("restoring the protection", move |protector| {
            let restored = protector.restore(change.id)?;
            Ok(if restored.skipped.is_empty() {
                "restored the protection".into()
            } else {
                "some memory was left alone, because the process has changed it".into()
            })
        });
    }

    /// Does something that affects the list of regions.
    fn with_protector(
        &mut self,
        label: &'static str,
        work: impl FnOnce(&Protector) -> Result<String> + Send + 'static,
    ) {
        let Some(protector) = self.protector.clone() else {
            return;
        };
        let work = move |_: &mut memforge_core::Control| {
            let result = work(&protector);
            (result, protector.regions(), protector.changes())
        };
        self.start(label, work, |app, (result, regions, changes)| {
            app.memory.changed = changes.into_iter().flat_map(|entry| entry.parts).collect();
            if let Ok(regions) = regions {
                app.memory.all = regions;
                app.memory.update();
            }
            if let Some(text) = app.check(result) {
                app.inform(text);
            }
        });
    }

    /// Restores every change before the process is let go. Returns what went
    /// wrong.
    fn restore_all(&mut self) -> Option<Error> {
        self.memory.changed.clear();
        let protector = self.protector.take()?;
        match protector.restore_all() {
            Ok(_) | Err(Error::ProcessExited(_)) => None,
            Err(error) => Some(error),
        }
    }

    // Scanner

    fn scanner_key(&mut self, key: KeyCode) {
        let scanner = &mut self.scanner;
        if scanner.selection.key(key, scanner.results.len()) {
            return;
        }
        match key {
            KeyCode::Char('e' | '/') => self.field = Some(Field::Condition),
            KeyCode::Char('s') => self.scan(),
            KeyCode::Char('S') if scanner.session.is_some() => self.save_results(false),
            KeyCode::Char('l') => self.load_results(),
            KeyCode::Char('w') if !scanner.results.is_empty() => {
                scanner.new_value.clear();
                self.field = Some(Field::NewValue);
            }
            KeyCode::Char('f') => {
                if let Some(result) = scanner.results.get(scanner.selection.index) {
                    self.freeze.input = result.value.to_string();
                    self.field = Some(Field::FreezeValue);
                }
            }
            KeyCode::Char('p') => {
                let selected = scanner.results.get(scanner.selection.index);
                if let Some(address) = selected.map(|result| result.address) {
                    self.find_paths(address);
                }
            }
            KeyCode::Char('m') => {
                if let Some(result) = scanner.results.get(scanner.selection.index) {
                    let (address, len) = (result.address, result.value.to_bytes().len());
                    self.watch(address, self.scanner.data_type, len);
                }
            }
            KeyCode::Char('t') if scanner.session.is_some() => {
                self.error("the type is fixed until a new scan is begun with n");
            }
            KeyCode::Char('t') => {
                let types = MemoryDataType::ALL;
                let current = types.iter().position(|entry| *entry == scanner.data_type);
                scanner.data_type = types[current.map_or(0, |index| (index + 1) % types.len())];
            }
            KeyCode::Char('n') => {
                if !self.is_busy() {
                    self.scanner.session = None;
                    self.scanner.results.clear();
                    self.inform("ready for a new scan");
                }
            }
            KeyCode::Enter => {
                let selected = scanner.results.get(scanner.selection.index);
                if let Some(address) = selected.map(|result| result.address) {
                    self.edit(address, self.scanner.data_type);
                }
            }
            _ => {}
        }
    }

    /// Runs the first scan, or the next one if there are results.
    fn scan(&mut self) {
        let text = match self.scanner.condition.trim() {
            "" => "unknown",
            text => text,
        };
        let parsed = Comparison::parse(self.scanner.data_type, text);
        let Some(comparison) = self.check(parsed) else {
            return;
        };
        let Some(memory) = self.attached() else {
            return;
        };
        if self.is_busy() {
            return;
        }
        let query = ScanQuery::new(self.scanner.data_type, comparison);
        let filter = RegionFilter {
            writable: self.settings.writable_only,
            ..RegionFilter::default()
        };
        // A failed scan must not lose the results of the one before.
        let previous = self.scanner.session.take();
        let work = move |control: &mut memforge_core::Control| {
            let memory = memory.as_ref();
            let (session, result) = match previous {
                Some(mut session) => {
                    let result = session.next(memory, &query.comparison, control);
                    (Some(session), result)
                }
                None => {
                    let started = memforge_app::regions(memory, &filter).and_then(|regions| {
                        let options = ScanOptions::default();
                        ScanSession::start(memory, &regions, &query, &options, control)
                    });
                    match started {
                        Ok(session) => (Some(Box::new(session)), Ok(())),
                        Err(error) => (None, Err(error)),
                    }
                }
            };
            let shown: Vec<ScanResult> = session
                .iter()
                .flat_map(|session| session.results().take(SHOWN_RESULTS))
                .collect();
            (session, shown, result)
        };
        self.start("scanning", work, |app, (session, shown, result)| {
            app.scanner.session = session;
            app.scanner.results = shown;
            app.scanner.selection = Selection::default();
            app.check(result);
        });
    }

    /// The results of the attached program.
    fn results_file(&mut self) -> Option<PathBuf> {
        let memory = self.attached()?;
        Some(self.folder.join(results_file_name(&memory.process().name)))
    }

    fn save_results(&mut self, overwrite: bool) {
        let Some(file) = self.results_file() else {
            return;
        };
        if self.is_busy() {
            return;
        }
        if !overwrite && file.exists() {
            self.pending = Some(Pending::ReplaceResults(file));
            return;
        }
        let Some(session) = self.scanner.session.take() else {
            return;
        };
        let work = move |_: &mut memforge_core::Control| {
            let result = save_results(&file, &session, overwrite).map(|()| file);
            (session, result)
        };
        self.start("saving", work, |app, (session, result)| {
            app.scanner.session = Some(session);
            if let Some(file) = app.check(result) {
                app.inform(format!("saved to {}", file.display()));
            }
        });
    }

    /// Goes on with saved results, if they are from this run of the program.
    fn load_results(&mut self) {
        let (Some(file), Some(memory)) = (self.results_file(), self.attached()) else {
            return;
        };
        let work = move |_: &mut memforge_core::Control| {
            let session = load_results(&file)?;
            session.check_process(memory.as_ref())?;
            let shown: Vec<ScanResult> = session.results().take(SHOWN_RESULTS).collect();
            Ok((Box::new(session), shown))
        };
        self.start("loading", work, |app, result: Result<_>| {
            if let Some((session, shown)) = app.check(result) {
                app.scanner.data_type = session.data_type();
                app.scanner.session = Some(session);
                app.scanner.results = shown;
                app.scanner.selection = Selection::default();
                app.inform("loaded; the next scan shows the current values");
            }
        });
    }

    /// Asks before changing the selected result.
    fn propose_write(&mut self) {
        let text = self.scanner.new_value.clone();
        self.pending = self.change_of_result(&text).map(Pending::Write);
    }

    fn propose_freeze(&mut self) {
        let text = self.freeze.input.clone();
        self.pending = self.change_of_result(&text).map(Pending::Freeze);
    }

    fn change_of_result(&mut self, text: &str) -> Option<PendingWrite> {
        let result = self.scanner.results.get(self.scanner.selection.index)?;
        let (address, old) = (result.address, Some(result.value.clone()));
        let new = self.check(Value::parse(self.scanner.data_type, text))?;
        Some(PendingWrite { address, old, new })
    }

    fn change(&mut self, write: PendingWrite) {
        let Some(memory) = self.attached() else {
            return;
        };
        let identity = memory.process().identity();
        let platform = self.platform.clone();
        let PendingWrite { address, old, new } = write;
        let bytes = new.to_bytes();
        let work = move |_: &mut memforge_core::Control| {
            // The attached process stays open without the right to write.
            let memory = memforge_memory::open(platform.as_ref(), &identity)?;
            memforge_memory::write(memory.as_ref(), address, &bytes, &WriteOptions::default())
        };
        self.start("changing memory", work, move |app, result| {
            let Some(report) = app.check(result) else {
                return;
            };
            let current = match report.verification {
                Verification::Confirmed => {
                    app.inform(format!("changed {address} to {new}"));
                    Some(new.clone())
                }
                Verification::Different(bytes) => {
                    app.error("the process replaced the new value right away");
                    Value::decode(new.data_type(), &bytes)
                }
                Verification::Unreadable => {
                    app.error("changed, but the result could not be read back");
                    None
                }
            };
            if let Some(editor) = &mut app.memory.editor {
                if let Some(current) = &current {
                    editor.update(address, &current.to_bytes());
                }
                editor.written = Some(PendingWrite { address, old, new });
            }
            let results = &mut app.scanner.results;
            let shown = results.iter_mut().find(|result| result.address == address);
            if let (Some(shown), Some(current)) = (shown, current) {
                shown.value = current;
            }
        });
    }

    // Freeze

    fn freeze_result(&mut self, write: PendingWrite) {
        let Some(memory) = self.attached() else {
            return;
        };
        let PendingWrite { address, new, .. } = write;
        let (platform, engine) = (self.platform.clone(), self.freeze.engine.clone());
        let request = FreezeRequest {
            process: memory.process().identity(),
            address,
            value: new,
            interval: DEFAULT_INTERVAL,
            allow_shared: false,
        };
        self.start(
            "freezing",
            move |_| engine.add(platform.as_ref(), request),
            move |app, result| {
                if app.check(result).is_some() {
                    app.inform(format!(
                        "{address} is frozen; press 4 to see all such values"
                    ));
                }
            },
        );
    }

    fn selected_entry(&self) -> Option<FreezeEntry> {
        let entries = self.freeze.engine.entries();
        entries.into_iter().nth(self.freeze.selection.index)
    }

    fn freeze_key(&mut self, key: KeyCode) {
        let entries = self.freeze.engine.entries();
        if self.freeze.selection.key(key, entries.len()) {
            return;
        }
        let Some(entry) = entries.get(self.freeze.selection.index) else {
            return;
        };
        let engine = &self.freeze.engine;
        let result = match key {
            KeyCode::Char(' ') => engine.set_enabled(entry.id, !entry.enabled),
            KeyCode::Char('a') => {
                engine.set_all_enabled(!entries.iter().any(|entry| entry.enabled));
                Ok(())
            }
            KeyCode::Char('d') | KeyCode::Delete => engine.remove(entry.id),
            KeyCode::Char('e') => {
                self.freeze.input = entry.value.to_string();
                self.field = Some(Field::FrozenValue);
                Ok(())
            }
            KeyCode::Char('i') => {
                self.freeze.input = entry.interval.as_millis().to_string();
                self.field = Some(Field::Interval);
                Ok(())
            }
            _ => return,
        };
        self.status = None;
        self.check(result);
    }

    fn propose_refreeze(&mut self) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let new = Value::parse(entry.value.data_type(), &self.freeze.input);
        if let Some(new) = self.check(new) {
            let write = PendingWrite {
                address: entry.address,
                old: entry.current,
                new,
            };
            self.pending = Some(Pending::Refreeze(entry.id, write));
        }
    }

    fn set_interval(&mut self) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let set = parse_interval(&self.freeze.input)
            .and_then(|interval| self.freeze.engine.set_interval(entry.id, interval));
        self.check(set);
    }

    // Pointers

    /// Looks for paths that lead to `target`.
    fn find_paths(&mut self, target: MemoryAddress) {
        let Some(memory) = self.attached() else {
            return;
        };
        let options = PointerScanOptions {
            max_depth: self.settings.pointer_depth,
            max_offset: self.settings.pointer_offset,
            max_pointers: self.settings.pointer_limit,
            ..PointerScanOptions::default()
        };
        let writable = !self.settings.pointers_everywhere;
        let work = move |control: &mut memforge_core::Control| {
            let memory = memory.as_ref();
            let layout = Layout::new(memory)?;
            let filter = RegionFilter {
                writable,
                ..RegionFilter::default()
            };
            let regions = memforge_app::regions(memory, &filter)?;
            let found = scan_pointers(memory, &layout, &regions, target, &options, control)?;
            let resolutions = check_paths(memory, &layout, &found.paths, control)?;
            Ok((found, resolutions))
        };
        self.start("finding pointers", work, |app, result: Result<_>| {
            let Some((found, resolutions)) = app.check(result) else {
                return;
            };
            app.show_paths(found.paths, Some(resolutions));
            app.pointers.truncated = found.truncated;
            app.screen = Screen::Pointers;
            if app.pointers.paths.is_empty() {
                app.error("no path from a module leads there");
            }
        });
    }

    fn show_paths(&mut self, paths: Vec<PointerPath>, resolutions: Option<Vec<Resolution>>) {
        let pointers = &mut self.pointers;
        pointers.common = resolutions
            .as_ref()
            .and_then(|resolutions| targets(resolutions).first().copied());
        pointers.paths = match resolutions {
            Some(resolutions) => paths
                .into_iter()
                .zip(resolutions.into_iter().map(Some))
                .collect(),
            None => paths.into_iter().map(|path| (path, None)).collect(),
        };
    }

    fn pointers_key(&mut self, key: KeyCode) {
        let pointers = &mut self.pointers;
        if pointers.selection.key(key, pointers.paths.len()) {
            return;
        }
        match key {
            KeyCode::Char('l') => self.load_paths(),
            KeyCode::Char('r') if !pointers.paths.is_empty() => self.follow_paths(),
            KeyCode::Char('s') if !pointers.paths.is_empty() => self.save_paths(false),
            KeyCode::Char('k') => self.keep_target(),
            KeyCode::Enter => {
                let selected = pointers.paths.get(pointers.selection.index);
                let target = selected
                    .and_then(|(_, resolution)| resolution.as_ref())
                    .and_then(Resolution::target);
                match target {
                    Some(target) => self.edit(target, self.scanner.data_type),
                    None => self.error("this path leads nowhere; r follows all of them again"),
                }
            }
            _ => {}
        }
    }

    fn follow_paths(&mut self) {
        let Some(memory) = self.attached() else {
            return;
        };
        let paths = self.pointers.paths.iter().map(|(path, _)| path.clone());
        let paths: Vec<PointerPath> = paths.collect();
        let work = move |control: &mut memforge_core::Control| {
            let layout = Layout::new(memory.as_ref())?;
            let resolutions = check_paths(memory.as_ref(), &layout, &paths, control)?;
            Ok((paths, resolutions))
        };
        self.start("following pointers", work, |app, result: Result<_>| {
            if let Some((paths, resolutions)) = app.check(result) {
                app.show_paths(paths, Some(resolutions));
            }
        });
    }

    /// Removes the paths that do not lead to the same place as the selected one.
    fn keep_target(&mut self) {
        if self.is_busy() {
            return;
        }
        let target = |entry: &(PointerPath, Option<Resolution>)| {
            entry.1.as_ref().and_then(Resolution::target)
        };
        let pointers = &mut self.pointers;
        let selected = pointers.paths.get(pointers.selection.index);
        let Some(wanted) = selected.and_then(target) else {
            self.error("this path leads nowhere; r follows all of them again");
            return;
        };
        pointers.paths.retain(|entry| target(entry) == Some(wanted));
        let count = pointers.paths.len();
        pointers.common = Some((wanted, count));
        pointers.selection = Selection::default();
        self.inform(format!("kept {count} paths"));
    }

    /// The list of the attached program.
    fn paths_file(&mut self) -> Option<PathBuf> {
        let memory = self.attached()?;
        Some(self.folder.join(paths_file_name(&memory.process().name)))
    }

    fn save_paths(&mut self, overwrite: bool) {
        let Some(file) = self.paths_file() else {
            return;
        };
        if !overwrite && file.exists() {
            self.pending = Some(Pending::Replace(file));
            return;
        }
        let paths = self.pointers.paths.iter().map(|(path, _)| path.clone());
        let paths: Vec<PointerPath> = paths.collect();
        self.start(
            "saving",
            move |_| save_paths(&file, &paths, overwrite).map(|()| file),
            |app, result| {
                if let Some(file) = app.check(result) {
                    app.inform(format!("saved to {}", file.display()));
                }
            },
        );
    }

    fn load_paths(&mut self) {
        let Some(file) = self.paths_file() else {
            return;
        };
        self.start(
            "loading",
            move |_| load_paths(&file),
            |app, result| {
                if let Some(paths) = app.check(result) {
                    app.show_paths(paths, None);
                    app.pointers.truncated = false;
                    app.pointers.selection = Selection::default();
                    app.follow_paths();
                }
            },
        );
    }

    // Monitor

    fn watch(&mut self, address: MemoryAddress, data_type: MemoryDataType, len: usize) {
        let Some(memory) = self.attached() else {
            return;
        };
        let request = WatchRequest {
            address,
            data_type,
            len,
            name: String::new(),
            group: String::new(),
            interval: memforge_monitor::DEFAULT_INTERVAL,
        };
        let added = self.monitor.engine.add(memory, request);
        if self.check(added).is_some() {
            self.inform(format!(
                "watching {address}; press 6 to see all such values"
            ));
        }
    }

    /// Adds the place that was typed.
    fn watch_place(&mut self) {
        let parsed = parse_watch(&self.monitor.input, self.scanner.data_type);
        let (Some((location, name)), Some(memory)) = (self.check(parsed), self.attached()) else {
            return;
        };
        if let Some(data_type) = self.check(name.resolve(memory.process())) {
            let len = data_type.width().unwrap_or(WATCHED_BYTES);
            self.at_place(location, move |app, address| {
                app.watch(address, data_type, len);
            });
        }
    }

    fn selected_watch(&self) -> Option<Watch> {
        let watches = self.monitor.engine.watches();
        watches.into_iter().nth(self.monitor.selection.index)
    }

    fn monitor_key(&mut self, key: KeyCode) {
        let watches = self.monitor.engine.watches();
        if self.monitor.selection.key(key, watches.len()) {
            return;
        }
        if key == KeyCode::Char('a') {
            self.monitor.input.clear();
            self.field = Some(Field::WatchPlace);
            return;
        }
        let Some(watch) = watches.into_iter().nth(self.monitor.selection.index) else {
            return;
        };
        let (field, input) = match key {
            KeyCode::Char('n') => (Field::WatchName, watch.name),
            KeyCode::Char('g') => (Field::WatchGroup, watch.group),
            KeyCode::Char('i') => {
                let interval = watch.interval.as_millis().to_string();
                (Field::WatchInterval, interval)
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                let removed = self.monitor.engine.remove(watch.id);
                self.check(removed);
                return;
            }
            KeyCode::Enter => return self.edit(watch.address, watch.data_type),
            _ => return,
        };
        self.monitor.input = input;
        self.field = Some(field);
    }

    fn edit_watch(&mut self, field: Field) {
        let Some(watch) = self.selected_watch() else {
            return;
        };
        let engine = &self.monitor.engine;
        let text = self.monitor.input.trim();
        let result = match field {
            Field::WatchName => engine.set_name(watch.id, text.into()),
            Field::WatchGroup => engine.set_group(watch.id, text.into()),
            _ => parse_interval(text).and_then(|interval| engine.set_interval(watch.id, interval)),
        };
        // Another group is at another place in the list.
        let moved = engine
            .watches()
            .iter()
            .position(|entry| entry.id == watch.id);
        self.monitor.selection.index = moved.unwrap_or(0);
        self.status = None;
        self.check(result);
    }

    // Snapshots

    fn refresh_snapshots(&mut self) {
        let folder = self.folder.clone();
        self.start(
            "listing snapshots",
            move |_| list_snapshots(&folder),
            |app, result| {
                if let Some(files) = app.check(result) {
                    app.snapshots.files = files;
                }
            },
        );
    }

    fn snapshots_key(&mut self, key: KeyCode) {
        let snapshots = &mut self.snapshots;
        if let Some(comparison) = &snapshots.comparison {
            snapshots.changes.key(key, comparison.changes.len());
            return;
        }
        if snapshots.selection.key(key, snapshots.files.len()) {
            return;
        }
        let selected = snapshots
            .files
            .get(snapshots.selection.index)
            .map(|file| file.path.clone());
        match (key, selected) {
            (KeyCode::Char('r'), _) => self.refresh_snapshots(),
            (KeyCode::Char('c'), _) => self.propose_snapshot(),
            (KeyCode::Char('b'), Some(path)) => snapshots.base = Some(path),
            (KeyCode::Char('d'), Some(path)) => self.compare_with(path),
            (KeyCode::Enter, Some(path)) => self.verify(path),
            _ => {}
        }
    }

    fn propose_snapshot(&mut self) {
        let Some(memory) = self.attached() else {
            return;
        };
        let regions = self.memory.shown.clone();
        let size = selected_bytes(&regions);
        if size == 0 {
            self.error("none of the regions on the memory screen is readable");
            return;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let name = default_snapshot_name(
            memory.process().pid,
            now.map_or(0, |elapsed| elapsed.as_secs()),
        );
        self.pending = Some(Pending::Snapshot(PendingSnapshot {
            regions,
            path: self.folder.join(name),
            size,
        }));
    }

    /// Does what was proposed only after a clear yes.
    fn answer(&mut self, key: KeyCode) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        if !matches!(key, KeyCode::Char('y' | 'Y')) {
            self.inform(match pending {
                Pending::Snapshot(_) => "no snapshot was created",
                Pending::Replace(_) | Pending::ReplaceResults(_) => "the list was not saved",
                _ => "nothing was changed",
            });
            return;
        }
        match pending {
            Pending::Snapshot(snapshot) => self.capture(snapshot),
            Pending::Write(write) => self.change(write),
            Pending::Freeze(write) => self.freeze_result(write),
            Pending::Protect(plan) => self.protect(plan),
            Pending::Replace(_) => self.save_paths(true),
            Pending::ReplaceResults(_) => self.save_results(true),
            Pending::Refreeze(id, write) => {
                let set = self.freeze.engine.set_value(id, write.new);
                self.check(set);
            }
        }
    }

    fn capture(&mut self, pending: PendingSnapshot) {
        let Some(memory) = self.attached() else {
            return;
        };
        let options = CaptureOptions {
            compress: self.settings.compress,
            ..CaptureOptions::default()
        };
        let PendingSnapshot { regions, path, .. } = pending;
        let work = move |control: &mut memforge_core::Control| {
            save_snapshot(memory.as_ref(), &regions, &options, &path, false, control)
        };
        self.start("capturing", work, |app, result| {
            if let Some(summary) = app.check(result) {
                app.refresh_snapshots();
                let size = format_size(summary.info.captured_bytes);
                app.inform(format!("saved {size} of memory"));
            }
        });
    }

    fn verify(&mut self, path: PathBuf) {
        let file = path.clone();
        self.start(
            "verifying",
            move |control| open_snapshot(&file)?.verify(control),
            move |app, result| {
                if let Ok(_) | Err(Error::InvalidFile(_)) = &result {
                    app.snapshots.intact.insert(path, result.is_ok());
                }
                if let Some(info) = app.check(result) {
                    app.inform(format!("intact, SHA-256 {}", info.integrity_hash));
                }
            },
        );
    }

    fn compare_with(&mut self, new: PathBuf) {
        let Some(base) = self.snapshots.base.clone() else {
            self.error("press b on the older snapshot first");
            return;
        };
        self.start(
            "comparing",
            move |control| {
                compare(
                    open_snapshot(&base)?,
                    open_snapshot(&new)?,
                    &CompareOptions::default(),
                    control,
                )
            },
            |app, result| {
                if let Some(comparison) = app.check(result) {
                    app.snapshots.comparison = Some(Box::new(comparison));
                    app.snapshots.changes = Selection::default();
                }
            },
        );
    }

    // Settings

    fn settings_key(&mut self, key: KeyCode) {
        let count = self.settings.entries().len();
        if self.settings.selection.key(key, count) {
            return;
        }
        match key {
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right => self.settings.change(false),
            KeyCode::Left => self.settings.change(true),
            _ => {}
        }
    }
}

/// Parses an address or a pointer path, with a type behind it if it is not
/// `default`.
fn parse_watch(text: &str, default: MemoryDataType) -> Result<(PointerPath, TypeName)> {
    let text = text.trim();
    // The names of modules can contain spaces, too.
    let is_type = |word: &str| !word.contains(['+', ',']) && word.parse::<MemoryAddress>().is_err();
    match text.rsplit_once(char::is_whitespace) {
        Some((place, word)) if is_type(word) => Ok((parse_location(place)?, word.parse()?)),
        _ => Ok((parse_location(text)?, TypeName::Fixed(default))),
    }
}

fn parse_interval(text: &str) -> Result<Duration> {
    let parsed = text.trim().parse().map(Duration::from_millis);
    parsed.map_err(|_| Error::InvalidInput("the interval is a whole number of milliseconds".into()))
}

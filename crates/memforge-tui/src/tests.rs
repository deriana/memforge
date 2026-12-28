//! Uses the interface like a person would, drawing to memory.

#[path = "../../memforge-app/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Screen};
use crate::view;
use common::{FakePlatform, FakeProcess};

struct Session {
    app: App,
    platform: Arc<FakePlatform>,
    memory: Arc<FakeProcess>,
    folder: tempfile::TempDir,
}

impl Session {
    fn start() -> Self {
        Self::with_memory(
            FakeProcess::new()
                .map(0x1000, vec![0; 0x1000])
                .map(0x5000, vec![0xAB; 0x1000]),
        )
    }

    fn with_memory(memory: FakeProcess) -> Self {
        let platform = Arc::new(FakePlatform::default());
        let memory = Arc::new(memory);
        platform.start(7, 1, Some(memory.clone()));
        platform.start(12, 1, None);
        let folder = tempfile::tempdir().unwrap();
        let mut app = App::new(platform.clone(), folder.path().into(), true);
        app.refresh_processes();
        app.wait();
        Self {
            app,
            platform,
            memory,
            folder,
        }
    }

    fn press(&mut self, key: KeyCode) {
        self.app.key(KeyEvent::new(key, KeyModifiers::NONE));
    }

    /// Presses a key for each character and waits for what they started.
    fn enter(&mut self, keys: &str) {
        for key in keys.chars() {
            self.press(match key {
                '\n' => KeyCode::Enter,
                key => KeyCode::Char(key),
            });
            self.app.wait();
        }
    }

    /// Waits until another thread has made the screen show all of `texts`.
    fn waits_for(&mut self, texts: &[&str]) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            let screen = self.screen();
            if texts.iter().all(|text| screen.contains(text)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.shows(texts);
    }

    fn value(&self, address: u64) -> i32 {
        let mut bytes = [0; 4];
        let address = memforge_core::MemoryAddress::new(address);
        memforge_core::ProcessMemory::read(&*self.memory, address, &mut bytes).unwrap();
        i32::from_ne_bytes(bytes)
    }

    fn screen_sized(&mut self, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| view::draw(frame, &mut self.app))
            .unwrap();
        terminal.backend().to_string()
    }

    fn screen(&mut self) -> String {
        self.screen_sized(120, 30)
    }

    /// Checks that the screen contains all of `texts`.
    fn shows(&mut self, texts: &[&str]) {
        let screen = self.screen();
        for text in texts {
            assert!(screen.contains(text), "{text:?} is missing:\n{screen}");
        }
    }
}

#[test]
fn processes_are_filtered_and_attached() {
    let mut session = Session::start();
    session.shows(&[
        "2 processes by pid",
        "/bin/app",
        "not tried",
        "no process attached",
    ]);
    session.enter("/12\n");
    session.shows(&["1 processes", "filter: 12"]);
    session.enter("\n");
    session.shows(&["Error: permission denied", "denied"]);

    session.enter("/");
    session.press(KeyCode::Esc);
    session.enter("\n");
    assert_eq!(session.app.screen, Screen::Memory);
    session.shows(&["attached to fake (pid 7)", "2 regions", "0x000000005000"]);

    session.enter("1x");
    session.shows(&["no process attached", "detached"]);
    session.enter("2");
    session.shows(&["0 regions"]);
}

#[test]
fn memory_is_shown_as_bytes() {
    let mut session = Session::start();
    session.enter("\n");
    session.press(KeyCode::Down);
    session.enter("\n");
    session.shows(&["Bytes at 0x000000005000", "ab ab ab"]);
    let screen = session.screen_sized(80, 24);
    assert!(screen.contains(&".".repeat(16)), "{screen}");
    session.press(KeyCode::PageUp);
    session.app.wait();
    session.shows(&["Bytes at 0x000000004f00", "?? ?? ??"]);
    session.press(KeyCode::Esc);
    session.enter("x");
    session.shows(&["0 regions, only executable"]);
    session.enter("xo");
    session.shows(&["2 regions, only rw-"]);
    session.enter("o");
    assert!(!session.screen().contains(", only"));
}

#[test]
fn memory_is_edited_without_a_scan() {
    let mut session = Session::with_memory(program(0x10000, 0x50000));
    session.enter("2g0x50000\n");
    session.shows(&["Error: no process is attached"]);
    session.enter("1\ngnowhere\n");
    session.shows(&["Error: invalid input"]);
    session.enter("ggame+0x5000\n");
    session.shows(&["Error: invalid input", "leads nowhere"]);
    session.enter("ggame+0x10,0x8\n");
    session.waits_for(&[
        "0x000000050108, rw-",
        "Value:     128 (i32)",
        "i8 -128",
        "not changed since",
    ]);
    // One line up and back again, and to the byte behind it.
    for key in [KeyCode::Up, KeyCode::Down, KeyCode::Right] {
        session.press(key);
        session.app.wait();
    }
    session.waits_for(&["0x000000050109, rw-", "Value:     0 (i32)"]);
    session.press(KeyCode::Left);
    session.memory.write(0x50108, &64i32.to_ne_bytes());
    session.waits_for(&["Value:     64 (i32)", " 40 00 00 00"]);
    session.memory.write(0x50108, &65i32.to_ne_bytes());
    session.waits_for(&["Value:     65 (i32)", "the process changed it"]);

    session.enter("w-2\n");
    session.shows(&["Change memory", "from 65 to -2"]);
    session.enter("y");
    assert_eq!(session.value(0x50108), -2);
    session.waits_for(&["you changed it from 65 to -2", "fe ff ff ff", "i8 -2"]);
    let screen = session.screen_sized(80, 24);
    assert!(screen.contains("you changed it from 65 to -2"), "{screen}");
    session.memory.write(0x50108, &1i32.to_ne_bytes());
    session.waits_for(&["but the process has replaced it"]);
    session.enter("tw70000\n");
    session.shows(&["This changes the u32", "from 1 to 70000"]);
    session.enter("nT");
    session.shows(&["(i32)"]);

    session.enter("f5\ny");
    session.waits_for(&["frozen at", "holding"]);
    session.enter("mp");
    assert_eq!(session.app.screen, Screen::Pointers);
    session.shows(&["1 of 1 paths lead to 0x000000050108"]);
    session.enter("6");
    session.waits_for(&["1 watched values"]);
    session.enter("agame+0x10,0x8 ptr\n");
    session.waits_for(&["2 watched values", "u64"]);
    session.enter("1x2");
    session.shows(&["0 regions"]);
}

#[test]
fn a_value_is_found_over_several_scans() {
    let mut session = Session::start();
    session.enter("3s");
    session.shows(&["Error: no process is attached"]);
    session.enter("1\n");
    session.memory.write(0x1010, &100i32.to_ne_bytes());
    session.memory.write(0x1100, &100i32.to_ne_bytes());
    session.enter("3e100\n");
    session.shows(&[
        "scan 1: 2 found",
        "0x000000001010",
        "0x000000001100",
        "Next scan",
    ]);

    session.memory.write(0x1100, &90i32.to_ne_bytes());
    session.app.scanner.condition.clear();
    session.enter("edecreased\n");
    session.shows(&["scan 2: 1 found", "90"]);
    // A mistake must not lose the results.
    session.app.scanner.condition.clear();
    session.enter("ebigger\n");
    session.shows(&["Error: invalid input", "scan 2: 1 found"]);
    session.enter("t");
    session.shows(&["the type is fixed"]);
    session.enter("nt");
    session.shows(&["First scan", "Type:      u32"]);
}

#[test]
fn results_are_saved_and_loaded() {
    let mut session = Session::start();
    session.enter("3l");
    session.shows(&["Error: no process is attached"]);
    session.enter("1\n3l");
    session.shows(&["Error:", "fake.results.txt"]);
    session.enter("S");
    assert!(
        session.app.status.as_ref().unwrap().is_error,
        "nothing to save"
    );
    session.memory.write(0x1010, &100i32.to_ne_bytes());
    session.enter("te101 +- 1\nS");
    session.shows(&["saved to", "scan 1: 1 found"]);
    session.enter("S");
    session.shows(&["Save the results", "exists already"]);
    session.enter("n");
    session.shows(&["the list was not saved"]);
    session.enter("Sy");
    session.shows(&["saved to"]);

    session.enter("ntl");
    session.shows(&[
        "loaded",
        "Type:      u32",
        "scan 1: 1 found",
        "0x000000001010",
    ]);
    session.memory.write(0x1010, &95i32.to_ne_bytes());
    session.app.scanner.condition.clear();
    session.enter("edecreased by 5\n");
    session.shows(&["scan 2: 1 found", "95"]);

    // The program was started again, so its addresses are different.
    session.platform.stop(7);
    let other = FakeProcess::with_start_time(2).map(0x1000, vec![0; 0x1000]);
    session.platform.start(7, 2, Some(Arc::new(other)));
    session.enter("1r\n3l");
    session.shows(&["Error:", "no scan yet"]);
}

#[test]
fn a_result_is_changed_after_confirmation() {
    let mut session = Session::start();
    session.enter("\n");
    session.enter("3w");
    assert!(session.app.field.is_none(), "there is nothing to change");
    session.memory.write(0x1010, &128i32.to_ne_bytes());
    session.enter("e128\nw9999\n");
    session.shows(&["Change memory", "from 128 to 9999"]);
    session.enter("n");
    session.shows(&["nothing was changed"]);
    assert_eq!(session.value(0x1010), 128);
    session.enter("w9999\ny");
    session.shows(&["changed 0x000000001010 to 9999", "9999 "]);
    assert_eq!(session.value(0x1010), 9999);
    session.enter("wabc\n");
    session.shows(&["Error: invalid input"]);

    // Another process took over the pid.
    session.platform.stop(7);
    let other = FakeProcess::with_start_time(2).map(0x1000, vec![0; 0x1000]);
    session.platform.start(7, 2, Some(Arc::new(other)));
    session.enter("w5\ny");
    session.shows(&["Error: the results belong to"]);
}

#[test]
fn a_result_is_frozen_until_the_process_is_detached() {
    let mut session = Session::start();
    session.enter("\n");
    session.memory.write(0x1010, &128i32.to_ne_bytes());
    // The current value is suggested.
    session.enter("3e128\nf");
    session.shows(&["Freeze at: 128"]);
    session.enter("0\n");
    session.shows(&["Freeze a value", "from 128 to 1280"]);
    session.enter("n");
    session.shows(&["nothing was changed"]);
    session.enter("f0\ny4");
    session.waits_for(&["1 frozen values", ", 1 frozen", "1280", "100 ms", "holding"]);
    session.memory.write(0x1010, &5i32.to_ne_bytes());
    let deadline = Instant::now() + Duration::from_secs(20);
    while session.value(0x1010) != 1280 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }

    session.enter("e1\n");
    session.shows(&["to 12801"]);
    session.enter("yi0\n");
    session.waits_for(&["12801 ", "1000 ms"]);
    session.enter("ix\n");
    session.shows(&["Error: invalid input: the interval"]);
    session.enter(" ");
    session.waits_for(&["off"]);
    let screen = session.screen_sized(80, 24);
    assert!(screen.contains("9 Setup"), "{screen}");
    assert!(!screen.contains(", 1 frozen"), "{screen}");
    // Again for the same place.
    session.enter("3f\ny");
    session.shows(&["Error: invalid input: entry 1 already freezes"]);

    session.enter("4a");
    session.waits_for(&["holding"]);
    session.enter("1x");
    session.enter("4");
    session.shows(&["No frozen values", "no process attached"]);
    assert!(session.app.freeze.engine.entries().is_empty());
}

/// A program with a variable at `module + 0x10` that leads to 128.
fn program(module: u64, heap: u64) -> FakeProcess {
    let memory = FakeProcess::new()
        .map(module, vec![0; 0x1000])
        .map(heap, vec![0; 0x1000]);
    memory.name_module(module, "/games/game");
    memory.write(module + 0x10, &(heap + 0x100).to_ne_bytes());
    memory.write(heap + 0x108, &128i32.to_ne_bytes());
    memory
}

#[test]
fn pointers_lead_to_a_value_after_a_restart() {
    let mut session = Session::with_memory(program(0x10000, 0x50000));
    session.enter("5");
    session.shows(&["No pointer paths"]);
    session.enter("l");
    session.shows(&["Error: no process is attached"]);
    session.enter("1\n3e128\np");
    assert_eq!(session.app.screen, Screen::Pointers);
    session.shows(&[
        "1 of 1 paths lead to 0x000000050108",
        "game+0x10",
        "0x8",
        "valid",
    ]);
    let screen = session.screen_sized(80, 24);
    assert!(screen.contains("game+0x10"), "{screen}");
    session.enter("s");
    session.shows(&["saved to", "fake.pointers.txt"]);
    session.enter("s");
    session.shows(&["exists already"]);
    session.enter("n");
    session.shows(&["the list was not saved"]);
    session.enter("sy");
    session.shows(&["saved to"]);

    // The program starts again and is loaded elsewhere.
    session.platform.stop(7);
    let restarted = Arc::new(program(0x30000, 0x90000));
    session.platform.start(8, 2, Some(restarted));
    session.enter("1r");
    session.app.processes.selection.index = 0;
    session.enter("\n5");
    session.shows(&["1 paths", "not checked"]);
    session.enter("r");
    session.shows(&["1 of 1 paths lead to 0x000000090108"]);
    // The same with the file.
    session.app.pointers.paths.clear();
    session.enter("l");
    session.shows(&["1 of 1 paths lead to 0x000000090108"]);
    session.app.pointers.paths[0].0.offsets = vec![0x5000];
    session.enter("r");
    session.shows(&["broken: an offset leaves the memory"]);
    session.enter("k");
    session.shows(&["Error: this path leads nowhere"]);
    session.enter("lk");
    session.shows(&["kept 1 paths"]);
    session.enter("\n");
    session.shows(&["Bytes at 0x000000090108", "80 00 00 00"]);
}

#[test]
fn values_are_watched_in_groups() {
    let mut session = Session::start();
    session.enter("6a0x10\n");
    session.shows(&["No watched values", "Error: no process is attached"]);
    session.enter("1\n");
    session.memory.write(0x1010, &128i32.to_ne_bytes());
    session.enter("3e128\nm");
    session.shows(&["watching 0x000000001010; press 6"]);
    session.enter("6nhealth\nga player\n");
    session.waits_for(&["1 watched values", "a player", "health", "128", "250 ms"]);
    session.enter("i0\n");
    session.waits_for(&["2500 ms"]);
    session.press(KeyCode::Char('i'));
    for _ in 0..4 {
        session.press(KeyCode::Backspace);
    }
    session.enter("10\n");
    session.memory.write(0x1010, &64i32.to_ne_bytes());
    session.waits_for(&["128 -> 64", " 10 ms", "watching, last read"]);
    let screen = session.screen_sized(80, 24);
    assert!(screen.contains("health"), "{screen}");

    session.enter("a0x5000 bytes\na0x9000 f32\n");
    session.waits_for(&["3 watched values", "AB AB AB", "unreadable"]);
    session.enter("a0x5000 word\n");
    session.shows(&["Error: invalid input: unknown data type"]);
    // The new ones have no group, so they come first.
    session.enter("gz\n");
    assert_eq!(session.app.monitor.selection.index, 2);
    session.enter("d");
    session.shows(&["2 watched values", "f32"]);
    session.enter("1x6");
    session.shows(&["No watched values"]);
}

#[test]
fn protection_is_changed_and_restored() {
    let mut session = Session::start();
    session.enter("\n");
    let protection = |session: &Session| {
        let regions = memforge_core::ProcessMemory::regions(&*session.memory);
        regions.unwrap()[0].permissions.to_string()
    };
    session.enter("u");
    session.shows(&["Error: the protection of this region has not been changed"]);
    // The current one is suggested.
    session.enter("c");
    session.shows(&["new protection: rw-"]);
    session.app.memory.protection.clear();
    session.enter("r--\n");
    session.shows(&["now:       rw-", "requested: r--", "4.0 KiB"]);
    session.enter("n");
    session.shows(&["nothing was changed"]);
    assert_eq!(protection(&session), "rw-");

    let request = |session: &mut Session, text: &str| {
        session.enter("c");
        session.app.memory.protection.clear();
        session.enter(text);
        session.enter("\n");
    };
    request(&mut session, "r--");
    session.enter("y");
    session.shows(&["r-- was rw-", ", protection changed", "press u to restore"]);
    assert_eq!(protection(&session), "r--");
    let screen = session.screen_sized(80, 24);
    assert!(screen.contains("r-- was rw-"), "{screen}");
    request(&mut session, "none");
    session.shows(&["Error: the protection", "restore change 1"]);
    session.enter("u");
    session.shows(&["restored the protection"]);
    assert_eq!(protection(&session), "rw-");
    request(&mut session, "r-x");
    session.shows(&["Error: the protection", "was not changed"]);
    assert_eq!(protection(&session), "rw-");

    // Letting the process go restores it as well.
    request(&mut session, "none");
    session.enter("y");
    assert_eq!(protection(&session), "---");
    session.enter("1x");
    session.shows(&["detached"]);
    assert_eq!(protection(&session), "rw-");
    session.enter("\n");
    request(&mut session, "none");
    session.enter("y");
    let memory = session.memory.clone();
    drop(session);
    let regions = memforge_core::ProcessMemory::regions(&*memory).unwrap();
    assert_eq!(regions[0].permissions.to_string(), "rw-");
}

#[test]
fn a_scan_can_be_cancelled_while_the_interface_responds() {
    // Takes seconds, or at least half a second with 64 processors.
    let memory = (1..=1600).fold(FakeProcess::new(), |memory, index| {
        memory.map(index * 0x1000, vec![0; 16])
    });
    let mut session = Session::with_memory(memory);
    session.enter("\n");
    session.memory.slow_down(Duration::from_millis(20));
    session.enter("3");
    session.press(KeyCode::Char('s'));
    let pressed = Instant::now();
    session.press(KeyCode::Char('5'));
    session.press(KeyCode::Char('3'));
    session.press(KeyCode::Char('s'));
    let screen = session.screen();
    // Far less than the scan takes, even on a busy machine.
    assert!(pressed.elapsed() < Duration::from_secs(1));
    assert!(screen.contains("scanning"), "{screen}");
    session.press(KeyCode::Esc);
    session.app.wait();
    session.shows(&["Error: cancelled", "no scan yet"]);
}

#[test]
fn snapshots_are_created_verified_and_compared() {
    let mut session = Session::start();
    session.enter("7c");
    session.shows(&["Error: no process is attached"]);
    session.enter("1\n7c");
    session.shows(&["Create a snapshot", "8.0 KiB", "passwords"]);
    session.enter("n");
    session.shows(&["no snapshot was created", "0 snapshots"]);
    session.enter("cy");
    session.shows(&["1 snapshots", "not verified", "saved 8.0 KiB"]);
    session.enter("\n");
    session.shows(&["intact, SHA-256"]);

    let files = || std::fs::read_dir(session.folder.path()).unwrap();
    let first = files().next().unwrap().unwrap().path();
    std::fs::rename(&first, session.folder.path().join("first.mfsnap")).unwrap();
    session.memory.write(0x1000, &[1, 2, 3]);
    session.enter("cy");
    let position = |app: &App, first: bool| {
        let is_first = |path: &std::path::Path| path.ends_with("first.mfsnap");
        let mut files = app.snapshots.files.iter();
        files
            .position(|file| is_first(&file.path) == first)
            .unwrap()
    };
    session.app.snapshots.selection.index = position(&session.app, true);
    session.enter("b");
    session.shows(&["base: first.mfsnap"]);
    session.app.snapshots.selection.index = position(&session.app, false);
    session.enter("d");
    session.shows(&["3 changed", "1 changes", "000000", "010203", "the same run"]);

    std::fs::write(session.folder.path().join("bad.mfsnap"), "text").unwrap();
    session.press(KeyCode::Esc);
    session.enter("r");
    session.shows(&["bad.mfsnap", "unusable"]);
}

#[test]
fn an_exit_is_noticed() {
    let mut session = Session::start();
    session.enter("\n");
    // Longer than one interval, in which nothing happens.
    std::thread::sleep(Duration::from_millis(1300));
    session.app.receive();
    session.shows(&["attached to fake (pid 7)"]);
    assert!(!session.app.target.as_ref().unwrap().exited);

    session.platform.stop(7);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !session.app.target.as_ref().unwrap().exited {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
        session.app.receive();
    }
    session.shows(&["(exited)", "the attached process has exited"]);
}

#[test]
fn names_cannot_control_the_terminal() {
    let mut session = Session::start();
    session.platform.rename(7, "a\u{1b}[2J");
    session.enter("r");
    let screen = session.screen();
    assert!(!screen.contains('\u{1b}'));
    assert!(screen.contains("a\u{fffd}[2J"));
}

#[test]
fn every_screen_fits_every_size() {
    let mut session = Session::start();
    session.enter("\n");
    for (width, height) in [(1, 1), (20, 5), (40, 10), (80, 24), (300, 100)] {
        for screen in "12345678?".chars() {
            session.enter(&screen.to_string());
            session.screen_sized(width, height);
        }
        session.press(KeyCode::Esc);
        session.enter("7c");
        session.screen_sized(width, height);
        session.enter("n");
    }
    session.enter("8");
    session.shows(&[
        "Capabilities on fake",
        "memory writing",
        "not implemented by this backend",
    ]);
    session.enter("9 ");
    session.shows(&["Scan only writable memory", "off", "4.0 KiB"]);
    session.press(KeyCode::End);
    session.shows(&["50 million"]);
    session.enter(" ");
    session.shows(&["100 million"]);
    session.press(KeyCode::Up);
    session.press(KeyCode::Up);
    session.enter(" ");
    session.shows(&["8.0 KiB"]);
    session.press(KeyCode::Left);
    session.press(KeyCode::Left);
    session.shows(&["2.0 KiB"]);
    session.enter("q");
    assert!(session.app.quit);
}

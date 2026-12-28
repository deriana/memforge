//! Freezes values of a process in memory.

#[path = "../../memforge-app/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{FakePlatform, FakeProcess};
use memforge_core::{Error, MemoryAddress, ProcessId, ProcessIdentity, ProcessMemory, Value};
use memforge_freeze::{
    FreezeEntry, FreezeId, FreezeRequest, FreezeStatus, Freezer, MAX_BYTES, MIN_INTERVAL,
};

struct Setup {
    freezer: Freezer,
    platform: FakePlatform,
    process: Arc<FakeProcess>,
}

impl Setup {
    fn new() -> Self {
        let platform = FakePlatform::default();
        let process = FakeProcess::with_start_time(5)
            .map(0x1000, vec![0; 0x1000])
            .map(0x5000, vec![0; 0x1000]);
        let process = Arc::new(process);
        platform.start(7, 5, Some(process.clone()));
        Self {
            freezer: Freezer::new(),
            platform,
            process,
        }
    }

    fn request(&self, address: u64, value: Value) -> FreezeRequest {
        FreezeRequest {
            process: identity(5),
            address: MemoryAddress::new(address),
            value,
            interval: MIN_INTERVAL,
            allow_shared: false,
        }
    }

    fn freeze(&self, address: u64, value: i32) -> FreezeId {
        let request = self.request(address, Value::I32(value));
        self.freezer.add(&self.platform, request).unwrap()
    }

    fn refusal(&self, request: FreezeRequest) -> Error {
        self.freezer.add(&self.platform, request).unwrap_err()
    }

    fn value(&self, address: u64) -> i32 {
        let mut bytes = [0; 4];
        let address = MemoryAddress::new(address);
        self.process.read(address, &mut bytes).unwrap();
        i32::from_ne_bytes(bytes)
    }

    fn set(&self, address: u64, value: i32) {
        self.process.write(address, &value.to_ne_bytes());
    }

    /// Waits until the entry looks as described.
    fn wait(&self, id: FreezeId, reached: impl Fn(&FreezeEntry) -> bool) -> FreezeEntry {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let entry = self.freezer.entry(id).unwrap();
            if reached(&entry) {
                return entry;
            }
            assert!(Instant::now() < deadline, "{entry:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn identity(start_time: u64) -> ProcessIdentity {
    ProcessIdentity {
        pid: ProcessId::new(7),
        name: "fake".into(),
        start_time: Some(start_time),
    }
}

#[test]
fn a_value_is_put_back() {
    let setup = Setup::new();
    let id = setup.freeze(0x1010, 100);
    let entry = setup.wait(id, |entry| entry.writes == 1);
    assert_eq!(entry.status, FreezeStatus::Holding);
    assert_eq!(entry.current, Some(Value::I32(100)));
    setup.set(0x1010, 90);
    setup.wait(id, |entry| entry.writes == 2);
    assert_eq!(setup.value(0x1010), 100);
    assert_eq!((setup.value(0x100c), setup.value(0x1014)), (0, 0));

    setup.freezer.set_value(id, Value::I32(50)).unwrap();
    setup.wait(id, |entry| entry.current == Some(Value::I32(50)));
    assert_eq!(setup.value(0x1010), 50);
    // As long as nothing changes, nothing is written.
    std::thread::sleep(MIN_INTERVAL * 5);
    assert_eq!(setup.freezer.entry(id).unwrap().writes, 3);
}

#[test]
fn a_value_that_is_turned_off_is_only_followed() {
    let setup = Setup::new();
    let ids = [setup.freeze(0x1000, 1), setup.freeze(0x1004, 2)];
    for id in ids {
        setup.wait(id, |entry| entry.status == FreezeStatus::Holding);
    }
    setup.freezer.set_enabled(ids[0], false).unwrap();
    // Lets a write that has already begun come to an end.
    setup.wait(ids[0], |entry| entry.status == FreezeStatus::Off);
    std::thread::sleep(MIN_INTERVAL * 5);
    setup.set(0x1000, 10);
    setup.set(0x1004, 20);
    let entry = setup.wait(ids[0], |entry| entry.current == Some(Value::I32(10)));
    assert_eq!(entry.status, FreezeStatus::Off);
    setup.wait(ids[1], |entry| entry.writes == 2);
    assert_eq!((setup.value(0x1000), setup.value(0x1004)), (10, 2));

    setup.freezer.set_all_enabled(false);
    assert!(setup.freezer.entries().iter().all(|entry| !entry.enabled));
    setup.freezer.set_all_enabled(true);
    setup.wait(ids[0], |entry| entry.writes == 2);
    assert_eq!(setup.value(0x1000), 1);
}

#[test]
fn a_failure_does_not_affect_other_values() {
    let setup = Setup::new();
    let (lost, kept) = (setup.freeze(0x5000, 1), setup.freeze(0x1000, 2));
    setup.wait(lost, |entry| entry.status == FreezeStatus::Holding);
    setup.process.unmap(0x5000);
    let entry = setup.wait(lost, |entry| {
        matches!(entry.status, FreezeStatus::Failed(_))
    });
    assert!(entry.status.to_string().contains("not mapped"));
    assert_eq!(entry.current, None);
    setup.set(0x1000, 0);
    setup.wait(kept, |entry| entry.writes == 2);
    assert_eq!(setup.value(0x1000), 2);
}

#[test]
fn an_exit_ends_the_entry() {
    let setup = Setup::new();
    let id = setup.freeze(0x1000, 1);
    setup.process.exit();
    let entry = setup.wait(id, |entry| entry.status == FreezeStatus::Exited);
    assert_eq!(entry.current, None);
    let error = setup.freezer.set_enabled(id, true).unwrap_err();
    assert!(matches!(error, Error::ProcessExited(_)), "{error}");
    setup.freezer.set_all_enabled(true);
    assert_eq!(
        setup.freezer.entry(id).unwrap().status,
        FreezeStatus::Exited
    );
    setup.freezer.remove(id).unwrap();
    assert!(setup.freezer.entries().is_empty());
}

#[test]
fn nothing_is_written_after_the_end() {
    let setup = Setup::new();
    let id = setup.freeze(0x1000, 1);
    setup.wait(id, |entry| entry.writes == 1);
    // Far away from the next look, so the thread has to be woken up.
    let hour = Duration::from_secs(3600);
    setup.freezer.set_interval(id, hour).unwrap();
    std::thread::sleep(MIN_INTERVAL * 2);
    let Setup {
        freezer, process, ..
    } = setup;
    let begun = Instant::now();
    drop(freezer);
    assert!(begun.elapsed() < Duration::from_secs(10));
    // Only the platform and this test still know the process.
    assert_eq!(Arc::strong_count(&process), 2);
}

#[test]
fn every_value_gets_its_turn() {
    let setup = Setup::new();
    // One look at all of them takes far longer than the interval.
    setup.process.slow_down(Duration::from_millis(1));
    let ids: Vec<FreezeId> = (0..100)
        .map(|index| setup.freeze(0x1000 + index * 4, 7))
        .collect();
    for id in &ids {
        setup.wait(*id, |entry| entry.writes == 1);
    }
    for index in 0..100 {
        setup.set(0x1000 + index * 4, 0);
    }
    for id in &ids {
        setup.wait(*id, |entry| entry.writes == 2);
    }
}

#[test]
fn impossible_requests_are_refused() {
    let setup = Setup::new();
    let request = |address| setup.request(address, Value::I32(1));
    setup.freeze(0x1000, 1);

    let error = setup.refusal(request(0x1002));
    assert!(error.to_string().contains("already freezes"), "{error}");
    let error = setup.refusal(request(0x9000));
    assert!(matches!(error, Error::Unwritable { .. }), "{error}");
    let error = setup.refusal(FreezeRequest {
        interval: Duration::ZERO,
        ..request(0x1100)
    });
    assert!(matches!(error, Error::InvalidInput(_)), "{error}");
    let error = setup.refusal(FreezeRequest {
        process: identity(6),
        ..request(0x1100)
    });
    assert!(matches!(error, Error::ProcessMismatch { .. }), "{error}");
    let error = setup.refusal(setup.request(0x1100, Value::Bytes(vec![0; MAX_BYTES + 1])));
    assert!(matches!(error, Error::LimitExceeded(_)), "{error}");

    let id = setup.freeze(0x1100, 1);
    assert_eq!(setup.freezer.entries().len(), 2);
    assert!(setup.freezer.set_value(id, Value::U8(1)).is_err());
    setup.freezer.clear();
    assert!(setup.freezer.remove(id).is_err());
}

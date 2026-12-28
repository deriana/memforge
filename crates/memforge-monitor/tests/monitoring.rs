//! Watches values of a process in memory.

#[path = "../../memforge-scanner/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use common::FakeProcess;
use memforge_core::{Error, MemoryAddress, MemoryDataType, Value};
use memforge_monitor::{
    MAX_BYTES, MAX_HISTORY, MAX_WATCHES, MIN_INTERVAL, Monitor, Watch, WatchId, WatchRequest,
    WatchStatus,
};

fn start() -> (Arc<FakeProcess>, Monitor) {
    let process = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    (Arc::new(process), Monitor::new())
}

fn request(address: u64, data_type: MemoryDataType, len: usize) -> WatchRequest {
    WatchRequest {
        address: MemoryAddress::new(address),
        data_type,
        len,
        name: String::new(),
        group: String::new(),
        interval: MIN_INTERVAL,
    }
}

fn number(address: u64) -> WatchRequest {
    request(address, MemoryDataType::I32, 4)
}

/// Waits until the watch looks as described.
fn wait(monitor: &Monitor, id: WatchId, reached: impl Fn(&Watch) -> bool) -> Watch {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let watch = monitor.watch(id).unwrap();
        if reached(&watch) {
            return watch;
        }
        assert!(Instant::now() < deadline, "{watch:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn changes_are_recorded() {
    let (process, monitor) = start();
    let started = SystemTime::now();
    let id = monitor.add(process.clone(), number(0x1010)).unwrap();
    let first = wait(&monitor, id, |watch| watch.current.is_some());
    assert_eq!(first.current, Some(Value::I32(0)));
    assert_eq!(
        (first.changes, first.previous, first.changed),
        (0, None, None)
    );
    assert!(first.updated.unwrap() >= started);

    for value in 1..=3 {
        process.write(0x1010, &i32::to_ne_bytes(value * 10));
        wait(&monitor, id, |watch| watch.changes == value as u64);
    }
    let watch = monitor.watch(id).unwrap();
    assert_eq!(watch.current, Some(Value::I32(30)));
    assert_eq!(watch.previous, Some(Value::I32(20)));
    let changes = monitor.changes_after(id, 1);
    let numbers: Vec<_> = changes
        .iter()
        .map(|change| (change.number, change.old.clone(), change.new.clone()))
        .collect();
    let expected = [(2, 10, 20), (3, 20, 30)];
    let expected = expected.map(|(number, old, new)| (number, Value::I32(old), Value::I32(new)));
    assert_eq!(numbers, expected);
    assert_eq!(watch.changed, Some(changes[1].time));
}

#[test]
fn the_history_is_limited() {
    let (process, monitor) = start();
    let id = monitor.add(process.clone(), number(0x1010)).unwrap();
    wait(&monitor, id, |watch| watch.current.is_some());
    let count = MAX_HISTORY as u64 + 3;
    for value in 1..=count {
        process.write(0x1010, &(value as i32).to_ne_bytes());
        wait(&monitor, id, |watch| watch.changes == value);
    }
    let changes = monitor.changes_after(id, 0);
    assert_eq!(changes.len(), MAX_HISTORY);
    assert_eq!(
        (changes[0].number, changes.last().unwrap().number),
        (4, count)
    );
}

#[test]
fn a_value_that_is_not_a_number_does_not_change_all_the_time() {
    let (process, monitor) = start();
    process.write(0x1000, &f32::NAN.to_ne_bytes());
    let id = monitor
        .add(process.clone(), request(0x1000, MemoryDataType::F32, 4))
        .unwrap();
    let first = wait(&monitor, id, |watch| watch.updated.is_some());
    let later = wait(&monitor, id, |watch| watch.updated > first.updated);
    assert_eq!(later.changes, 0);
}

#[test]
fn unreadable_memory_and_an_exit_are_reported() {
    let (process, monitor) = start();
    process.write(0x1ffc, &5i32.to_ne_bytes());
    // The second one reaches beyond the mapping.
    let id = monitor.add(process.clone(), number(0x1ffc)).unwrap();
    let outside = monitor.add(process.clone(), number(0x1ffe)).unwrap();
    wait(&monitor, id, |watch| watch.current == Some(Value::I32(5)));
    wait(&monitor, outside, |watch| {
        watch.status == WatchStatus::Unreadable
    });

    process.unmap(0x1000);
    let watch = wait(&monitor, id, |watch| {
        watch.status == WatchStatus::Unreadable
    });
    assert_eq!((watch.current, watch.changes), (None, 0));

    process.exit();
    wait(&monitor, id, |watch| watch.status == WatchStatus::Exited);
    wait(&monitor, outside, |watch| {
        watch.status == WatchStatus::Exited
    });
    // Nothing holds on to it any more, not even the thread for long.
    let deadline = Instant::now() + Duration::from_secs(20);
    while Arc::strong_count(&process) > 1 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn watches_are_grouped_and_edited() {
    let (process, monitor) = start();
    let ids = [0x1000, 0x1010, 0x1020].map(|at| monitor.add(process.clone(), number(at)).unwrap());
    monitor.set_group(ids[0], "player".into()).unwrap();
    monitor.set_group(ids[2], "player".into()).unwrap();
    monitor.set_name(ids[2], "health".into()).unwrap();
    let interval = Duration::from_secs(60);
    monitor.set_interval(ids[2], interval).unwrap();
    let watches = monitor.watches();
    let order: Vec<_> = watches.iter().map(|watch| watch.id).collect();
    assert_eq!(order, [ids[1], ids[0], ids[2]]);
    assert_eq!(
        (watches[2].name.as_str(), watches[2].interval),
        ("health", interval)
    );

    monitor.remove(ids[1]).unwrap();
    assert!(monitor.remove(ids[1]).is_err());
    assert!(monitor.set_name(ids[1], String::new()).is_err());
    assert!(monitor.set_interval(ids[0], Duration::ZERO).is_err());
    monitor.clear();
    assert!(monitor.watches().is_empty());
}

#[test]
fn impossible_requests_are_refused() {
    let (process, monitor) = start();
    for request in [
        request(0x1000, MemoryDataType::I32, 8),
        request(0x1000, MemoryDataType::Bytes, 0),
        request(0x1000, MemoryDataType::Bytes, MAX_BYTES + 1),
        number(u64::MAX - 2),
        WatchRequest {
            interval: Duration::from_millis(1),
            ..number(0x1000)
        },
    ] {
        let error = monitor.add(process.clone(), request).unwrap_err();
        assert!(matches!(error, Error::InvalidInput(_)), "{error}");
    }
    for _ in 0..MAX_WATCHES {
        monitor.add(process.clone(), number(0x1000)).unwrap();
    }
    let error = monitor.add(process.clone(), number(0x1000)).unwrap_err();
    assert!(matches!(error, Error::LimitExceeded(_)), "{error}");
}

#[test]
fn a_slow_process_does_not_block_the_caller() {
    let (process, monitor) = start();
    process.slow_down(Duration::from_secs(2));
    let id = monitor.add(process.clone(), number(0x1000)).unwrap();
    // The thread is waiting for the process now.
    std::thread::sleep(Duration::from_millis(50));
    let asked = Instant::now();
    assert_eq!(monitor.watch(id).unwrap().status, WatchStatus::Starting);
    monitor.remove(id).unwrap();
    assert!(asked.elapsed() < Duration::from_secs(1));
    drop(monitor);
    assert_eq!(Arc::strong_count(&process), 1);
}

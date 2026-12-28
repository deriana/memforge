//! Tests the services on an in-memory platform.

mod common;

use std::sync::Arc;

use common::{FakePlatform, FakeProcess};
use memforge_app::{WatchEvent, Watcher, list_snapshots, save_snapshot};
use memforge_core::{Control, ProcessId, ProcessMemory};
use memforge_snapshot::CaptureOptions;

#[test]
fn a_restart_is_told_apart_from_other_instances() {
    let platform = FakePlatform::default();
    platform.start(1, 10, None);
    platform.start(2, 11, None);
    let mut watcher = Watcher::new(&platform, ProcessId::new(1)).unwrap();
    assert!(watcher.access_error().is_some());
    assert_eq!(watcher.poll(&platform).unwrap(), []);

    platform.stop(1);
    assert_eq!(watcher.poll(&platform).unwrap(), [WatchEvent::Exited]);
    // The other instance was already there.
    assert_eq!(watcher.poll(&platform).unwrap(), []);
    platform.start(3, 20, None);
    let events = watcher.poll(&platform).unwrap();
    assert!(matches!(&events[..], [WatchEvent::Restarted(info)] if info.pid.get() == 3));
    assert!(watcher.is_running());
}

#[test]
fn a_reused_pid_counts_as_an_exit_and_a_restart() {
    let platform = FakePlatform::default();
    platform.start(1, 10, None);
    let mut watcher = Watcher::new(&platform, ProcessId::new(1)).unwrap();
    platform.stop(1);
    platform.start(1, 20, None);
    assert_eq!(watcher.poll(&platform).unwrap(), [WatchEvent::Exited]);
    let events = watcher.poll(&platform).unwrap();
    assert!(matches!(&events[..], [WatchEvent::Restarted(_)]));
}

#[test]
fn changes_of_the_layout_and_the_name_are_reported() {
    let platform = FakePlatform::default();
    let memory = Arc::new(
        FakeProcess::new()
            .map(0x1000, vec![0; 0x1000])
            .map(0x5000, vec![0; 0x1000]),
    );
    platform.start(1, 10, Some(memory.clone()));
    let mut watcher = Watcher::new(&platform, ProcessId::new(1)).unwrap();
    memory.unmap(0x5000);
    platform.rename(1, "renamed");
    let events = watcher.poll(&platform).unwrap();
    let [
        WatchEvent::RegionsChanged(changes),
        WatchEvent::MetadataChanged { before, after },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!(changes.removed.len(), 1);
    assert_eq!(
        (before.name.as_str(), after.name.as_str()),
        ("app", "renamed")
    );
    assert_eq!(watcher.poll(&platform).unwrap(), []);
}

#[test]
fn snapshots_are_listed_with_their_state() {
    let folder = tempfile::tempdir().unwrap();
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    save_snapshot(
        &memory,
        &memory.regions().unwrap(),
        &CaptureOptions::default(),
        &folder.path().join("good.mfsnap"),
        false,
        &mut Control::default(),
    )
    .unwrap();
    std::fs::write(folder.path().join("bad.mfsnap"), "text").unwrap();
    std::fs::write(folder.path().join("other.txt"), "text").unwrap();
    let files = list_snapshots(folder.path()).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].metadata.as_ref().unwrap().process.name, "fake");
    assert!(files[1].metadata.is_err());
}

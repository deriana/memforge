//! Tests the services on an in-memory platform.

mod common;

use std::sync::Arc;

use common::{FakePlatform, FakeProcess};
use memforge_app::{
    SavedValue, WatchEvent, Watcher, find_paths, list_snapshots, load_paths, load_values,
    save_snapshot, save_values,
};
use memforge_core::{Control, MemoryAddress, MemoryDataType, ProcessId, ProcessMemory};
use memforge_pointer::{Layout, PointerPath};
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

/// Three variables of a program and the objects they point to.
fn program(objects: [u64; 3]) -> FakeProcess {
    let memory = FakeProcess::new()
        .map(0x40_0000, vec![0; 0x1000])
        .map(0x100_0000, vec![0; 0x8000]);
    memory.name_module(0x40_0000, "C:\\game.exe");
    for (index, object) in (0..).zip(objects) {
        memory.write(0x40_0100 + index * 8, &object.to_ne_bytes());
    }
    memory
}

#[test]
fn most_paths_decide_where_a_saved_value_is() {
    let memory = program([0x100_1000, 0x100_1000, 0x100_1000]);
    let target = MemoryAddress::new(0x100_1020);
    let control = &mut Control::default();
    let paths = find_paths(&memory, target, &[], control).unwrap();
    assert_eq!(paths.len(), 3, "{paths:?}");
    let value = SavedValue::new(" Money ", MemoryDataType::I32, paths).unwrap();
    assert_eq!(value.name, "Money");

    let find = |objects| {
        let memory = program(objects);
        let layout = Layout::new(&memory).unwrap();
        let place = value.find(&memory, &layout).unwrap();
        place.map(|place| (place.address.get(), place.certain))
    };
    assert_eq!(
        find([0x100_3000, 0x100_2000, 0x100_3000]),
        Some((0x100_3020, true))
    );
    assert_eq!(find([0x100_3000, 0, 0]), Some((0x100_3020, false)));
    assert_eq!(find([0, 0, 0]), None);

    // Only what has worked in both runs is kept.
    let memory = program([0x100_3000, 0x100_2000, 0x100_3000]);
    let target = MemoryAddress::new(0x100_3020);
    let proven = find_paths(&memory, target, &value.paths, control).unwrap();
    assert_eq!(proven.len(), 2);
    let nowhere = MemoryAddress::new(0x100_7000);
    assert!(find_paths(&program([0, 0, 0]), nowhere, &[], control).is_err());
}

#[test]
fn saved_values_survive() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("new").join("game.values.txt");
    assert_eq!(load_values(&file).unwrap(), []);
    let paths = |text: &str| -> Vec<PointerPath> {
        text.split(' ').map(|path| path.parse().unwrap()).collect()
    };
    let both = paths("game.exe+0x10,0x8 game.exe+0x18");
    let values = [
        SavedValue::new("Money in ¥", MemoryDataType::I32, both.clone()).unwrap(),
        SavedValue::new("Speed", MemoryDataType::F32, both[1..].to_vec()).unwrap(),
    ];
    save_values(&file, &values).unwrap();
    assert_eq!(load_values(&file).unwrap(), values);
    // It is a list of paths as well.
    assert_eq!(load_paths(&file).unwrap().len(), 3);

    for text in [
        "game.exe+0x10",
        "#value i32\n",
        "#value i32 a\n",
        "#value what a\ngame.exe+0x10",
        "#value bytes a\ngame.exe+0x10",
        "#value i32 a\n0x1000",
        "#value i32 a\n#value i32 b\ngame.exe+0x10",
        "#value i32 a\nnonsense",
    ] {
        std::fs::write(&file, text).unwrap();
        assert!(load_values(&file).is_err(), "accepted {text:?}");
    }
    for name in ["", "  ", "a\nb", &"a".repeat(61)] {
        assert!(SavedValue::new(name, MemoryDataType::I32, both.clone()).is_err());
    }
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

//! Runs the `memforge` program against the fixture process.

#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use common::Fixture;
use memforge_integration_tests::BUFFER_LEN;
use serde_json::{Value, json};

/// `MEMFORGE_CLI` can point to a different build of the program.
fn program() -> PathBuf {
    std::env::var_os("MEMFORGE_CLI")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_memforge-under-test").into())
        .into()
}

fn run_with(arguments: &[&str], input: &str) -> Output {
    let mut child = Command::new(program())
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The program may end without reading its input.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

/// The documents that a successful run printed.
fn documents(arguments: &[&str], input: &str) -> Vec<Value> {
    let output = run_with(&[&["--json"], arguments].concat(), input);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{arguments:?}: {errors}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            let mut document: Value = serde_json::from_str(line).unwrap();
            assert_eq!(document["schema"], 1);
            document["data"].take()
        })
        .collect()
}

fn document(arguments: &[&str]) -> Value {
    let mut documents = documents(arguments, "");
    assert_eq!(documents.len(), 1);
    documents.remove(0)
}

/// Exit code and kind of the error.
fn failure(arguments: &[&str]) -> (i32, String) {
    let output = run_with(&[&["--json"], arguments].concat(), "");
    let document: Value = serde_json::from_slice(&output.stderr).unwrap();
    let kind = document["error"]["kind"].as_str().unwrap().to_owned();
    (output.status.code().unwrap(), kind)
}

#[test]
fn processes_and_memory_are_shown() {
    let fixture = Fixture::start();
    let pid = fixture.pid().to_string();
    let listed = document(&["process", "list", "--filter", &pid]);
    let entry = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|process| process["pid"] == fixture.pid().get())
        .unwrap();
    assert!(entry["name"].as_str().unwrap().contains("memforge"));

    let inspected = document(&["process", "inspect", &pid]);
    assert_eq!(inspected["access"]["allowed"], true);

    let regions = document(&["memory", "regions", &pid, "--writable"]);
    assert!(!regions.as_array().unwrap().is_empty());

    let address = fixture.buffer.to_string();
    let memory = document(&["memory", "read", &pid, &address, "--length", "4"]);
    assert_eq!(memory[0]["bytes"], "00010203");
    assert_eq!(memory[0]["address"], address);

    let text = run_with(&["memory", "read", &pid, &address], "").stdout;
    assert!(String::from_utf8(text).unwrap().contains("30 31 32"));
    assert!(document(&["capabilities"])["capabilities"].is_array());
}

#[test]
fn a_value_is_changed_after_confirmation() {
    let mut fixture = Fixture::start();
    fixture.write(100, &128i32.to_ne_bytes());
    let pid = fixture.pid().to_string();
    let address = fixture.buffer.checked_add(100).unwrap().to_string();
    let write = ["memory", "write", &pid, &address, "9999"];

    // Without a terminal nobody can confirm.
    assert_eq!(failure(&write), (2, "invalid_input".into()));
    let unexpected = [&write[..], &["--yes", "--expect", "5"]].concat();
    assert_eq!(failure(&unexpected), (1, "unwritable".into()));
    assert_eq!(fixture.contents(100, 4), 128i32.to_ne_bytes());

    let changed = document(&[&write[..], &["--yes", "--expect", "128"]].concat());
    assert_eq!(changed["previous"], "128");
    assert_eq!(changed["current"], "9999");
    assert_eq!(changed["verified"], true);
    assert_eq!(fixture.contents(100, 4), 9999i32.to_ne_bytes());

    document(&["memory", "write", &pid, &address, "-1", "--yes"]);
    assert_eq!(fixture.contents(100, 4), [255; 4]);
    let text = run_with(&[&write[..], &["--yes"]].concat(), "").stdout;
    assert!(String::from_utf8(text).unwrap().contains("from -1 to 9999"));
}

#[test]
fn a_frozen_value_is_kept_until_the_process_exits() {
    let mut fixture = Fixture::start();
    fixture.write(100, &128i32.to_ne_bytes());
    let pid = fixture.pid().to_string();
    let address = fixture.buffer.checked_add(100).unwrap().to_string();
    let freeze = ["memory", "freeze", &pid, &address, "9999"];
    assert_eq!(failure(&freeze), (2, "invalid_input".into()));
    let impossible = failure(&["memory", "freeze", &pid, "0x10", "1", "--yes"]);
    assert_eq!(impossible, (1, "unwritable".into()));

    let child = Command::new(program())
        .arg("--json")
        .args(freeze)
        .args(["--yes", "--interval", "10"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = Guard(child);
    let mut lines =
        std::io::BufRead::lines(std::io::BufReader::new(child.0.stdout.take().unwrap()));
    let first = lines.next().unwrap().unwrap();
    assert!(first.contains("holding"), "{first}");
    for value in [9999i32, 5, -1] {
        // The process changes it, but not for long.
        fixture.write(100, &value.to_ne_bytes());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while fixture.contents(100, 4) != 9999i32.to_ne_bytes() {
            assert!(std::time::Instant::now() < deadline);
        }
    }
    fixture.stop();
    let last = lines.map(Result::unwrap).last().unwrap();
    assert!(last.contains("exited"), "{last}");
    assert!(child.0.wait().unwrap().success());
}

#[test]
fn watched_values_are_reported_until_the_process_exits() {
    let mut fixture = Fixture::start();
    fixture.write(100, &128i32.to_ne_bytes());
    let pid = fixture.pid().to_string();
    let address = fixture.buffer.checked_add(100).unwrap().to_string();
    let watch = ["memory", "watch", &pid];
    let refused = failure(&[&watch[..], &[&address, "--interval", "1"]].concat());
    assert_eq!(refused, (2, "invalid_input".into()));

    let child = Command::new(program())
        .arg("--json")
        .args(watch)
        .args([&format!("health={address}"), "0x10:f32", "--interval", "10"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = Guard(child);
    let lines = std::io::BufRead::lines(std::io::BufReader::new(child.0.stdout.take().unwrap()));
    let mut news = lines.map(|line| {
        let line: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        assert_eq!(line["kind"], "memory_watch");
        line["data"].clone()
    });
    let first = [news.next().unwrap(), news.next().unwrap()];
    let health = first
        .iter()
        .find(|entry| entry["name"] == "health")
        .unwrap();
    assert_eq!(
        (&health["event"], &health["value"]),
        (&"value".into(), &"128".into())
    );
    let other = first.iter().find(|entry| entry["name"] == "").unwrap();
    assert_eq!(
        (&other["event"], &other["type"]),
        (&"unreadable".into(), &"f32".into())
    );

    fixture.write(100, &100i32.to_ne_bytes());
    let change = news.next().unwrap();
    assert_eq!(change["event"], "changed");
    assert_eq!(
        (&change["previous"], &change["value"]),
        (&"128".into(), &"100".into())
    );
    fixture.stop();
    let last: Vec<_> = news.collect();
    assert_eq!(last.len(), 2, "{last:?}");
    assert!(
        last.iter().all(|entry| entry["event"] == "exited"),
        "{last:?}"
    );
    assert!(child.0.wait().unwrap().success());
}

#[cfg(target_os = "linux")]
#[test]
fn protection_cannot_be_changed_on_linux() {
    let fixture = Fixture::start();
    let (pid, address) = (fixture.pid().to_string(), fixture.buffer.to_string());
    let error = failure(&["memory", "protect", &pid, &address, "r--", "--yes"]);
    assert_eq!(error, (6, "unsupported".into()));
}

#[cfg(not(target_os = "linux"))]
#[test]
fn protection_is_changed_after_confirmation() {
    let mut fixture = Fixture::start();
    let pid = fixture.pid().to_string();
    // A page that holds nothing but the buffer, also if pages are large.
    let page = fixture.buffer.align_up(0x4000).unwrap();
    let offset = page.offset_from(fixture.buffer).unwrap() as usize;
    let page = page.to_string();
    let protect = ["memory", "protect", &pid, &page];

    let unconfirmed = failure(&[&protect[..], &["r--"]].concat());
    assert_eq!(unconfirmed, (2, "invalid_input".into()));
    let code = failure(&[&protect[..], &["rwx", "--yes"]].concat());
    assert_eq!(code, (1, "protection_unchanged".into()));

    let kept = document(&[&protect[..], &["r--", "--keep", "--yes"]].concat());
    assert_eq!(kept["event"], "changed");
    assert_eq!(kept["parts"][0]["before"], "rw-");
    let write = ["memory", "write", &pid, &page, "5", "--yes"];
    assert_eq!(failure(&write), (1, "unwritable".into()));
    let regions = document(&["memory", "regions", &pid, "--protection", "r--"]);
    let mut regions = regions.as_array().unwrap().iter();
    assert!(regions.any(|region| region["range"]["start"] == *page));
    document(&[&protect[..], &["rw-", "--keep", "--yes"]].concat());
    document(&write);
    assert_eq!(fixture.contents(offset, 4), 5i32.to_ne_bytes());

    // Without --keep it waits.
    let child = Command::new(program())
        .arg("--json")
        .args(protect)
        .args(["none", "--yes"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = Guard(child);
    let mut lines =
        std::io::BufRead::lines(std::io::BufReader::new(child.0.stdout.take().unwrap()));
    assert!(lines.next().unwrap().unwrap().contains("changed"));
    fixture.stop();
    let last = lines.map(Result::unwrap).last().unwrap();
    assert!(last.contains("exited"), "{last}");
    assert!(child.0.wait().unwrap().success());
}

#[test]
fn a_value_is_found_again_through_pointers() {
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str| folder.path().join(name).to_str().unwrap().to_owned();
    let (list, kept) = (file("list.txt"), file("kept.txt"));
    let first = Fixture::start();
    let pid = first.pid().to_string();
    let target = first.buffer.checked_add(0x40).unwrap().to_string();
    let scan = [
        "pointer", "scan", &pid, &target, "--depth", "2", "-o", &list,
    ];
    let found = document(&scan);
    assert_eq!(found["truncated"], false);
    assert!(found["count"].as_u64().unwrap() > 0);
    assert_eq!(failure(&scan).0, 1, "the file exists");

    let second = Fixture::start();
    let pid = second.pid().to_string();
    let target = second.buffer.checked_add(0x40).unwrap().to_string();
    let checked = document(&["pointer", "check", &pid, &list]);
    assert!(checked["targets"][0]["count"].as_u64().unwrap() > 0);
    let checked = document(&[
        "pointer", "check", &pid, &list, "--target", &target, "-o", &kept,
    ]);
    assert_eq!(checked["checked"], found["count"]);
    let path = checked["paths"][0]["path"].as_str().unwrap();
    let resolved = document(&["pointer", "resolve", &pid, path]);
    assert_eq!(resolved["target"], *target);
    let text = run_with(&["pointer", "resolve", &pid, path], "").stdout;
    assert!(String::from_utf8(text).unwrap().contains(&target));

    // The same from a snapshot.
    let snapshot = file("second.mfsnap");
    document(&["snapshot", "create", &pid, "-o", &snapshot, "--yes"]);
    let checked = document(&["pointer", "check", &snapshot, &kept, "--target", &target]);
    assert_eq!(checked["count"], checked["checked"]);

    let missing = document(&["pointer", "resolve", &pid, "none.exe+0x10,0x8"]);
    assert_eq!(missing["target"], Value::Null);
    assert_eq!(missing["broken"], "the module is not there");
    std::fs::write(&list, "nonsense").unwrap();
    let error = failure(&["pointer", "check", &pid, &list]);
    assert_eq!(error, (5, "invalid_file".into()));
}

#[test]
fn a_scan_goes_on_in_another_run() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.results.txt");
    let file = file.to_str().unwrap();
    let mut fixture = Fixture::start();
    fixture.write(100, &128.4f32.to_ne_bytes());
    let pid = fixture.pid().to_string();
    let address = fixture.buffer.checked_add(100).unwrap().to_string();

    let first = ["scan", &pid, "-t", "f32", "128 +- 0.5", "-w", "-o", file];
    let found = document(&first);
    assert_eq!(found["condition"], "= 128 +- 0.5");
    assert!(found["count"].as_u64().unwrap() > 0);
    assert_eq!(failure(&first).0, 1, "the file exists");
    let shown = document(&["scan", &pid, "--load", file]);
    assert_eq!(
        (&shown["count"], &shown["stage"]),
        (&found["count"], &1.into())
    );
    assert_eq!(shown["condition"], Value::Null);

    fixture.write(100, &(128.4f32 - 5.0).to_ne_bytes());
    let load = ["scan", &pid, "--load", file, "decreased by 5"];
    let found = document(&[&load[..], &["-o", file, "--force"]].concat());
    let is_it = |results: &Value| {
        let results = results.as_array().unwrap();
        results.iter().any(|result| result["address"] == *address)
    };
    assert_eq!(found["stage"], 2);
    assert!(is_it(&found["results"]));
    let shown = document(&["scan", &pid, "--load", file]);
    assert_eq!(
        (&shown["count"], &shown["stage"]),
        (&found["count"], &2.into())
    );

    let filtered = failure(&["scan", &pid, "--load", file, "--writable"]);
    assert_eq!(filtered, (2, "invalid_input".into()));
    let other = Fixture::start();
    let refused = failure(&["scan", &other.pid().to_string(), "--load", file]);
    assert_eq!(refused.0, 4, "{refused:?}");
    std::fs::write(file, "nonsense\n").unwrap();
    assert_eq!(failure(&load), (5, "invalid_file".into()));
}

#[test]
fn values_can_be_as_large_as_a_pointer() {
    let mut fixture = Fixture::start();
    let width = match fixture.architecture.as_str() {
        "x86" | "arm" => 4,
        _ => 8,
    };
    fixture.write(96, &[0xAA; 16]);
    let pid = fixture.pid().to_string();
    let address = fixture.buffer.checked_add(96).unwrap().to_string();
    let target = [&pid, &address, "0x7654321", "--type", "ptr", "--yes"];
    let written = document(&[&["memory", "write"], &target[..]].concat());
    assert_eq!(written["type"], format!("u{}", width * 8));
    let expected = [
        &0x765_4321u64.to_ne_bytes()[..width],
        &vec![0xAA; 16 - width],
    ]
    .concat();
    assert_eq!(fixture.contents(96, 16), expected);
    let found = document(&["scan", &pid, "0x7654321", "-t", "ptr", "-w"]);
    let results = found["results"].as_array().unwrap();
    assert!(results.iter().any(|result| result["address"] == *address));
}

#[test]
fn a_path_can_take_the_place_of_an_address() {
    let folder = tempfile::tempdir().unwrap();
    let list = folder.path().join("list.txt").to_str().unwrap().to_owned();
    let mut first = Fixture::start();
    let pid = first.pid().to_string();
    let target = first.buffer.checked_add(0x40).unwrap().to_string();
    let scan = ["pointer", "scan", &pid, &target, "--depth", "2"];
    document(&[&scan[..], &["-o", &list]].concat());
    first.stop();

    let mut fixture = Fixture::start();
    let pid = fixture.pid().to_string();
    let target = fixture.buffer.checked_add(0x40).unwrap().to_string();
    let kept = document(&["pointer", "check", &pid, &list, "--target", &target]);
    let path = kept["paths"][0]["path"].as_str().unwrap();
    let written = document(&["memory", "write", &pid, path, "77", "--yes"]);
    assert_eq!(written["address"], *target);
    assert_eq!(fixture.contents(0x40, 4), 77i32.to_ne_bytes());
    let read = document(&["memory", "read", &pid, path, "--length", "1"]);
    assert_eq!(read[0]["bytes"], "4d");
    let nowhere = failure(&["memory", "write", &pid, "none.exe+0x10", "1", "--yes"]);
    assert_eq!(nowhere, (2, "invalid_input".into()));
}

#[test]
fn several_values_are_frozen_at_once() {
    let mut fixture = Fixture::start();
    let before = fixture.contents(100, 8);
    let pid = fixture.pid().to_string();
    let place = |offset| fixture.buffer.checked_add(offset).unwrap().to_string();
    let (address, also) = (place(100), format!("{}:u8=200", place(104)));
    let freeze = ["memory", "freeze", &pid, &address, "9999", "--yes"];
    // If one of them is impossible, the others are left alone.
    for (wrong, error) in [
        ("0x10=1".to_owned(), (1, "unwritable".into())),
        (format!("{}=1", place(102)), (2, "invalid_input".into())),
    ] {
        assert_eq!(failure(&[&freeze[..], &["--also", &wrong]].concat()), error);
    }
    assert_eq!(fixture.contents(100, 8), before);

    let child = Command::new(program())
        .arg("--json")
        .args(freeze)
        .args(["--also", &also, "--interval", "10"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = Guard(child);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let expected = [&9999i32.to_ne_bytes()[..], &[200]].concat();
    while fixture.contents(100, 5) != expected {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    fixture.stop();
    let mut text = String::new();
    let mut stdout = child.0.stdout.take().unwrap();
    std::io::Read::read_to_string(&mut stdout, &mut text).unwrap();
    assert_eq!(text.matches("\"exited\"").count(), 2, "{text}");
    assert!(child.0.wait().unwrap().success());
}

#[test]
fn a_scan_is_narrowed_down_from_the_standard_input() {
    let mut fixture = Fixture::start();
    fixture.write(2000, &0x5EC2_E7A9i32.to_ne_bytes());
    let pid = fixture.pid().to_string();
    let arguments = ["scan", &pid, "0x5EC2E7A9", "--writable", "--interactive"];
    let stages = documents(&arguments, "unchanged\n> 0\nchanged\nquit\n");
    let expected = fixture.buffer.checked_add(2000).unwrap().to_string();
    let counts: Vec<u64> = stages
        .iter()
        .map(|stage| stage["count"].as_u64().unwrap())
        .collect();
    assert_eq!(counts.len(), 4);
    assert_eq!(counts[3], 0);
    let results = stages[2]["results"].as_array().unwrap();
    let found = results.iter().find(|result| result["address"] == *expected);
    assert_eq!(found.unwrap()["value"], 0x5EC2_E7A9i32.to_string());

    // An error must not go unnoticed in a script.
    let output = run_with(&arguments, "nonsense\n");
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn a_pattern_is_found() {
    let mut fixture = Fixture::start();
    fixture.write(4094, &[0xDE, 0xAD, 0x12, 0xEF]);
    let pid = fixture.pid().to_string();
    let found = document(&["scan", &pid, "-w", "--pattern", "DE AD ?? EF"]);
    let expected = fixture.buffer.checked_add(4094).unwrap().to_string();
    let results = found["results"].as_array().unwrap();
    assert!(results.iter().any(|result| result["address"] == *expected));
}

#[test]
fn snapshots_are_created_compared_and_exported() {
    let mut fixture = Fixture::start();
    let pid = fixture.pid().to_string();
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name).to_str().unwrap().to_owned();
    let (old, new, raw) = (path("old.mfsnap"), path("new.mfsnap"), path("raw.bin"));
    let create = [
        "snapshot",
        "create",
        &pid,
        "--writable",
        "--private",
        "--output",
    ];

    // Without a terminal nobody can confirm.
    let unconfirmed = failure(&[&create[..], &[&old]].concat());
    assert_eq!(unconfirmed, (2, "invalid_input".into()));
    assert!(!std::path::Path::new(&old).exists());

    document(&[&create[..], &[&old, "--yes"]].concat());
    fixture.write(1000, &[1, 2, 3]);
    document(&[&create[..], &[&new, "--yes"]].concat());
    assert_eq!(failure(&[&create[..], &[&new, "--yes"]].concat()).0, 1);

    let range = format!("{}+{BUFFER_LEN}", fixture.buffer);
    let result = document(&["snapshot", "compare", &old, &new, "--range", &range]);
    assert_eq!(result["same_process"], true);
    assert_eq!(result["bytes_changed"], 3);
    assert_eq!(result["changes"][0]["new"], "010203");

    let info = document(&["snapshot", "inspect", &old]);
    assert_eq!(info["metadata"]["process"]["pid"], fixture.pid().get());

    document(&["snapshot", "export", &old, &range, "--output", &raw]);
    let expected = memforge_integration_tests::initial_contents();
    assert_eq!(std::fs::read(&raw).unwrap(), expected);

    let mut damaged = std::fs::read(&old).unwrap();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 1;
    std::fs::write(&old, damaged).unwrap();
    assert_eq!(
        failure(&["snapshot", "inspect", &old]),
        (5, "invalid_file".into())
    );
}

#[test]
fn an_exit_ends_the_watch() {
    let mut fixture = Fixture::start();
    let pid = fixture.pid().to_string();
    let child = Command::new(program())
        .args(["--json", "process", "watch", &pid, "--interval", "20"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = Guard(child);
    let mut lines =
        std::io::BufRead::lines(std::io::BufReader::new(child.0.stdout.take().unwrap()));
    assert!(lines.next().unwrap().unwrap().contains("started"));
    fixture.stop();
    let last = lines.map(Result::unwrap).last().unwrap();
    assert!(last.contains("exited"), "{last}");
    assert!(child.0.wait().unwrap().success());
}

/// Ends the program even if the test fails.
struct Guard(std::process::Child);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Elsewhere there is no simple way to send Ctrl+C to a single program.
#[cfg(unix)]
#[test]
fn ctrl_c_stops_the_program() {
    use std::io::{BufRead, BufReader};
    let fixture = Fixture::start();
    let pid = fixture.pid().to_string();
    let address = fixture.buffer.to_string();
    // Watching is meant to be stopped, but waiting for a condition is not.
    for (arguments, code) in [
        (&["process", "watch", &pid][..], 0),
        (&["memory", "freeze", &pid, &address, "1", "--yes"], 0),
        (&["scan", &pid, "1", "-w", "-i"], 130),
    ] {
        let child = Command::new(program())
            .arg("--json")
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut child = Guard(child);
        // Otherwise `wait` closes it, and the end of the input also ends the scan.
        let _input = child.0.stdin.take();
        let mut output = BufReader::new(child.0.stdout.take().unwrap());
        output.read_line(&mut String::new()).unwrap();
        let interrupt = Command::new("kill")
            .args(["-INT", &child.0.id().to_string()])
            .status();
        assert!(interrupt.unwrap().success());
        assert_eq!(child.0.wait().unwrap().code(), Some(code), "{arguments:?}");
    }
}

#[test]
fn errors_have_their_own_exit_codes() {
    let unused = u32::MAX.to_string();
    let missing = failure(&["memory", "regions", &unused]);
    assert_eq!(missing, (4, "process_not_found".into()));
    assert_eq!(run_with(&["scan"], "").status.code(), Some(2));
    assert_eq!(
        run_with(&["scan", "1", "--type", "i128"], "").status.code(),
        Some(2)
    );
    assert_eq!(run_with(&[], "").status.code(), Some(2));
    assert_eq!(failure(&["tui"]).0, 2, "there is no terminal");
    assert!(run_with(&["--version"], "").status.success());
}

#[test]
fn an_agent_changes_a_value() {
    let mut fixture = Fixture::start();
    fixture.write(100, &1_234_567_891i32.to_ne_bytes());
    let pid = fixture.pid().get();
    let address = fixture.buffer.checked_add(100).unwrap().to_string();
    let mut server = Command::new(program())
        .args(["mcp", "--allow", &pid.to_string(), "--write"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap()).lines();
    let mut request = |method: &str, params: Value| -> Value {
        let message = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        writeln!(input, "{message}").unwrap();
        let mut response: Value = serde_json::from_str(&output.next().unwrap().unwrap()).unwrap();
        response["result"].take()
    };
    let started = request("initialize", json!({ "protocolVersion": "2025-11-25" }));
    assert_eq!(started["serverInfo"]["name"], "memforge");
    let mut call = |name: &str, arguments: Value| -> Value {
        let result = request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert_eq!(result["isError"], false, "{result}");
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    assert_eq!(
        call("list_processes", json!({}))["processes"][0]["pid"],
        pid
    );
    let found = call(
        "start_scan",
        json!({ "pid": pid, "type": "i32", "condition": "1234567891", "limit": 200 }),
    );
    let results = found["results"].as_array().unwrap();
    assert!(results.iter().any(|result| result["address"] == address));
    let write = json!({
        "pid": pid, "address": address, "type": "i32", "expected": "1234567891", "value": "9999",
    });
    assert_eq!(call("write_value", write)["current"], "9999");
    let paths = call(
        "find_pointer_paths",
        json!({ "pid": pid, "address": address }),
    );
    let path = &paths["paths"][0];
    let read = json!({ "pid": pid, "address": path, "type": "i32" });
    assert_eq!(call("read_value", read)["value"], "9999");
    assert_eq!(fixture.contents(100, 4), 9999i32.to_ne_bytes());

    // It ends together with the client.
    drop(input);
    let end = server.wait_with_output().unwrap();
    assert!(end.status.success());
    let log = String::from_utf8(end.stderr).unwrap();
    assert!(
        log.contains("changed i32") && !log.contains("9999"),
        "{log}"
    );
    assert_eq!(failure(&["mcp", "--allow", "4294967295"]).0, 4);
}

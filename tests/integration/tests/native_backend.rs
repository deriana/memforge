//! Tests the backend of the current operating system.
//!
//! Only the fixture process is ever attached to. On macOS the tests need root.
//! `MEMFORGE_FIXTURE` can point to a different build of the fixture, for
//! example a 32-bit one.

#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use memforge_core::{
    Capability, Error, IdentityMatch, MemoryAddress, MemoryType, ProcessId, ProcessMemory,
};
use memforge_integration_tests::{BUFFER_LEN, initial_contents};
use memforge_platform::native;

struct Fixture {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    buffer: MemoryAddress,
    architecture: String,
}

impl Fixture {
    fn start() -> Self {
        let mut child = Command::new(fixture_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the fixture does not start");
        let input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let mut words = line.split_ascii_whitespace();
        assert_eq!(words.next(), Some("ready"));
        Self {
            buffer: words.next().unwrap().parse().unwrap(),
            architecture: words.next().unwrap().to_owned(),
            child,
            input,
            output,
        }
    }

    fn pid(&self) -> ProcessId {
        ProcessId::new(self.child.id())
    }

    fn attach(&self) -> Box<dyn ProcessMemory> {
        native().attach(self.pid()).expect("cannot attach")
    }

    fn set(&mut self, offset: usize, byte: u8) {
        writeln!(self.input, "set {offset} {byte}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        assert_eq!(line.trim_end(), "ok");
    }

    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop();
    }
}

fn fixture_path() -> PathBuf {
    std::env::var_os("MEMFORGE_FIXTURE")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_memforge-fixture").into())
        .into()
}

fn read(memory: &dyn ProcessMemory, address: MemoryAddress, len: usize) -> Vec<u8> {
    let mut buffer = vec![0; len];
    assert_eq!(memory.read(address, &mut buffer).unwrap(), len);
    buffer
}

#[test]
fn process_metadata() {
    let fixture = Fixture::start();
    let platform = native();
    let listed = platform.processes().unwrap();
    let found = |pid: u32| {
        listed
            .iter()
            .find(|process| process.pid.get() == pid)
            .expect("the process is not listed")
    };
    let process = found(fixture.pid().get());

    let file_name = fixture_path().file_name().unwrap().to_owned();
    assert_eq!(process.name, file_name.to_str().unwrap());
    assert!(process.path.as_ref().unwrap().ends_with(&process.name));
    assert_eq!(
        process.parent_pid.map(ProcessId::get),
        Some(std::process::id())
    );
    assert!(process.owner.is_some());
    assert_eq!(process.owner, found(std::process::id()).owner);
    let expected = match fixture.architecture.as_str() {
        "aarch64" => "arm64",
        other => other,
    };
    assert_eq!(process.architecture.unwrap().to_string(), expected);

    let looked_up = platform.process(fixture.pid()).unwrap();
    let attached = fixture.attach();
    for other in [&looked_up, attached.process()] {
        assert_eq!(
            process.identity().compare(&other.identity()),
            IdentityMatch::Same
        );
    }
}

#[test]
fn regions_describe_the_buffer_and_the_program() {
    let fixture = Fixture::start();
    let memory = fixture.attach();
    let regions = memory.regions().unwrap();
    assert!(
        regions
            .windows(2)
            .all(|pair| pair[0].range.end() <= pair[1].range.start()),
        "regions overlap or are out of order"
    );

    let buffer = regions
        .iter()
        .find(|region| region.range.contains(fixture.buffer))
        .expect("the buffer is in no region");
    assert!(buffer.is_readable());
    assert_eq!(buffer.permissions.to_string(), "rw-");
    assert_eq!(buffer.memory_type, MemoryType::Anonymous);
    assert_eq!(buffer.shared, Some(false));

    let name = &memory.process().name;
    assert!(
        regions.iter().any(|region| {
            region.permissions.execute
                && region.memory_type == MemoryType::Image
                && region
                    .backing
                    .as_ref()
                    .is_some_and(|path| path.ends_with(name.as_str()))
        }),
        "the program's own code is not listed"
    );
}

#[test]
fn reads_known_contents_and_sees_changes() {
    let mut fixture = Fixture::start();
    let memory = fixture.attach();
    let mut expected = initial_contents();
    assert_eq!(read(memory.as_ref(), fixture.buffer, BUFFER_LEN), expected);

    let odd_address = fixture.buffer.checked_add(4095).unwrap();
    assert_eq!(read(memory.as_ref(), odd_address, 3), expected[4095..4098]);

    fixture.set(1000, 255);
    expected[1000] = 255;
    assert_eq!(read(memory.as_ref(), fixture.buffer, BUFFER_LEN), expected);
    assert_eq!(memory.read(fixture.buffer, &mut []).unwrap(), 0);
}

#[test]
fn a_read_across_the_end_of_mapped_memory_is_partial() {
    let fixture = Fixture::start();
    let memory = fixture.attach();
    let regions = memory.regions().unwrap();
    // Several candidates, because the kernel refuses to copy some mappings.
    let partial = regions.iter().enumerate().any(|(index, region)| {
        let end = region.range.end();
        let followed = regions
            .get(index + 1)
            .is_some_and(|next| next.range.start() == end && next.is_readable());
        if !region.is_readable() || followed {
            return false;
        }
        let start = MemoryAddress::new(end.get() - 100);
        matches!(memory.read(start, &mut [0; 200]), Ok(100))
    });
    assert!(partial, "no read stopped at the end of a region");
}

#[test]
fn unmapped_memory_is_unreadable() {
    let fixture = Fixture::start();
    let result = fixture.attach().read(MemoryAddress::new(0), &mut [0; 8]);
    assert!(
        matches!(&result, Err(Error::Unreadable(range)) if range.size() == 8),
        "{result:?}"
    );
}

#[test]
fn termination_is_reported() {
    let mut fixture = Fixture::start();
    let memory = fixture.attach();
    fixture.stop();
    let pid = fixture.pid();
    let is_exit = |error: &Error| matches!(error, Error::ProcessExited(exited) if *exited == pid);

    let error = memory.read(fixture.buffer, &mut [0; 8]).unwrap_err();
    assert!(is_exit(&error), "{error:?}");
    let error = memory.regions().unwrap_err();
    assert!(is_exit(&error), "{error:?}");

    drop(memory);
    let error = native().attach(pid).err().unwrap();
    assert!(matches!(error, Error::ProcessNotFound(_)), "{error:?}");
}

#[test]
fn an_unknown_pid_is_not_found() {
    // Above the highest pid that any of the systems hands out.
    let pid = ProcessId::new(0x7fff_fff0);
    for error in [
        native().process(pid).err().unwrap(),
        native().attach(pid).err().unwrap(),
    ] {
        assert!(matches!(error, Error::ProcessNotFound(_)), "{error:?}");
    }
}

#[test]
fn reported_capabilities_match_what_the_tests_use() {
    let capabilities = native().capabilities();
    for capability in Capability::ALL {
        assert_eq!(
            capabilities.get(capability).is_usable(),
            capability != Capability::MemoryWriting,
            "{capability}"
        );
    }
}

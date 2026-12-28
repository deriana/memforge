//! Starts and controls the fixture process.

#![allow(dead_code)] // each test uses a part of it

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use memforge_core::{MemoryAddress, ProcessId, ProcessMemory};
use memforge_platform::native;

/// A running fixture process, which ends with this value.
pub struct Fixture {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    pub buffer: MemoryAddress,
    pub architecture: String,
}

impl Fixture {
    pub fn start() -> Self {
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

    pub fn pid(&self) -> ProcessId {
        ProcessId::new(self.child.id())
    }

    pub fn attach(&self) -> Box<dyn ProcessMemory> {
        native().attach(self.pid()).expect("cannot attach")
    }

    /// Overwrites a part of the buffer.
    pub fn write(&mut self, offset: usize, bytes: &[u8]) {
        for (index, byte) in bytes.iter().enumerate() {
            writeln!(self.input, "set {} {byte}", offset + index).unwrap();
            let mut line = String::new();
            self.output.read_line(&mut line).unwrap();
            assert_eq!(line.trim_end(), "ok");
        }
    }

    /// A part of the buffer as the process itself sees it.
    pub fn contents(&mut self, offset: usize, len: usize) -> Vec<u8> {
        (offset..offset + len)
            .map(|offset| {
                writeln!(self.input, "get {offset}").unwrap();
                let mut line = String::new();
                self.output.read_line(&mut line).unwrap();
                line.trim_end()
                    .strip_prefix("ok ")
                    .unwrap()
                    .parse()
                    .unwrap()
            })
            .collect()
    }

    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop();
    }
}

/// `MEMFORGE_FIXTURE` can point to a different build of the fixture, for
/// example a 32-bit one.
pub fn fixture_path() -> PathBuf {
    std::env::var_os("MEMFORGE_FIXTURE")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_memforge-fixture").into())
        .into()
}

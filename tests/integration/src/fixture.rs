//! A process with known memory contents, controlled through its standard input.
//!
//! It prints `ready <address> <architecture>` and then answers each command
//! with `ok`:
//!
//! - `set <offset> <byte>` changes one byte of the buffer.
//! - `exit`, or the end of the input, ends the process.

use std::hint::black_box;
use std::io::{BufRead, Write};

fn main() {
    let mut buffer = memforge_integration_tests::initial_contents();
    let mut out = std::io::stdout();
    let mut reply = |text: String| {
        writeln!(out, "{text}")
            .and_then(|()| out.flush())
            .expect("the test closed the output");
    };
    reply(format!(
        "ready {} {}",
        black_box(&mut buffer).as_ptr().addr(),
        std::env::consts::ARCH
    ));

    for line in std::io::stdin().lock().lines() {
        let line = line.expect("the input is not readable");
        match line.split(' ').collect::<Vec<_>>()[..] {
            ["set", offset, byte] => {
                let offset: usize = offset.parse().expect("invalid offset");
                buffer[offset] = byte.parse().expect("invalid byte");
                // Another process reads the buffer, which the compiler cannot
                // know. This keeps it from dropping the write.
                black_box(&mut buffer);
                reply("ok".into());
            }
            ["exit"] => break,
            _ => panic!("unknown command: {line}"),
        }
    }
}

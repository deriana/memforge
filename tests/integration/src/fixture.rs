//! A process with known memory contents, controlled through its standard input.
//!
//! It prints `ready <address> <architecture>` and then answers each command
//! with `ok`:
//!
//! - `get <offset>` adds one byte of the buffer to the answer.
//! - `set <offset> <byte>` changes one byte of the buffer.
//! - `exit`, or the end of the input, ends the process.
//!
//! A variable of the program points to an object on the heap, which points to the
//! buffer. The pointer scan has to find this path.
//!
//! On Linux it lets every process of the same user access its memory. With the
//! usual setting of Yama only its parent could, but the tests also run the
//! `memforge` program next to it.

use std::hint::black_box;
use std::io::{BufRead, Write};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};

struct Holder {
    _name: [usize; 4],
    _buffer: *const u8,
}

static HOLDER: AtomicPtr<Holder> = AtomicPtr::new(null_mut());

#[cfg(any(target_os = "linux", target_os = "android"))]
fn allow_access() {
    // SAFETY: this option takes one number and touches no memory. It fails
    // without Yama, and then nothing needs to be allowed.
    unsafe { libc::prctl(libc::PR_SET_PTRACER, libc::PR_SET_PTRACER_ANY) };
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn allow_access() {}

fn main() {
    allow_access();
    let mut buffer = memforge_integration_tests::initial_contents();
    let holder = Box::new(Holder {
        _name: [0; 4],
        _buffer: buffer.as_ptr(),
    });
    // It stays there until the process ends.
    HOLDER.store(Box::leak(holder), Ordering::SeqCst);
    black_box(&HOLDER);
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
            ["get", offset] => {
                let offset: usize = offset.parse().expect("invalid offset");
                // Another process may have changed it.
                let byte = black_box(&mut buffer)[offset];
                reply(format!("ok {byte}"));
            }
            ["exit"] => break,
            _ => panic!("unknown command: {line}"),
        }
    }
}

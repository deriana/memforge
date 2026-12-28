//! Counts how often a scan allocates memory. See docs/performance.md.
//!
//! `cargo bench -p memforge-scanner --bench allocations`

#[path = "../tests/common/mod.rs"]
mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use common::FakeProcess;
use memforge_core::{Control, ProcessMemory};
use memforge_scanner::{Comparison, MemoryDataType, ScanOptions, ScanQuery, ScanSession, Value};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: every call is passed on unchanged to the system allocator, which
// meets the requirements. Counting does not allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        // SAFETY: the caller keeps the contract of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from `System` with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn main() {
    println!("{:>8} {:>12} {:>12}", "MiB", "no matches", "unknown");
    for size in [16, 64, 256] {
        let memory = FakeProcess::new().map(0x1_0000, vec![0; size << 20]);
        let regions = memory.regions().unwrap();
        let count = |comparison| {
            let query = ScanQuery::new(MemoryDataType::I32, comparison);
            let options = ScanOptions::default();
            let run = || {
                ScanSession::start(&memory, &regions, &query, &options, &mut Control::default())
                    .unwrap()
            };
            // The first run also starts the threads.
            run();
            let before = ALLOCATIONS.load(Relaxed);
            let session = run();
            let count = ALLOCATIONS.load(Relaxed) - before;
            drop(session);
            count
        };
        let exact = count(Comparison::Exact(Value::I32(1)));
        let unknown = count(Comparison::Unknown);
        println!("{size:>8} {exact:>12} {unknown:>12}");
    }
}

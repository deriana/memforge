//! Speed of a pointer scan, on memory that costs nothing to read.
//!
//! `cargo bench -p memforge-pointer`

#[path = "../tests/common/mod.rs"]
mod common;

use common::{HEAP, Program};
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use memforge_core::{Control, MemoryAddress};
use memforge_pointer::{PointerScanOptions, scan};

const SIZE: usize = 64 << 20;

/// Every fourth value is a pointer to a random place, as in a program with many
/// small objects.
fn program() -> Program {
    let program = Program::new(SIZE);
    let mut state = 1u64;
    for address in (HEAP..HEAP + SIZE as u64).step_by(32) {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        program.pointer(address, HEAP + (state >> 33) % SIZE as u64);
    }
    program.pointer(common::MODULE + 0x1000, HEAP + 0x5000);
    program
}

fn pointers(criterion: &mut Criterion) {
    let program = program();
    let layout = program.layout();
    let regions = program.regions();
    let mut group = criterion.benchmark_group("pointer scan");
    group.throughput(Throughput::Bytes(SIZE as u64));
    for depth in [1, 5] {
        let options = PointerScanOptions {
            max_depth: depth,
            max_offset: 0x100,
            ..PointerScanOptions::default()
        };
        group.bench_function(format!("depth {depth}"), |bencher| {
            bencher.iter(|| {
                let target = MemoryAddress::new(HEAP + 0x10_0000);
                let control = &mut Control::default();
                scan(&program, &layout, &regions, target, &options, control).unwrap()
            });
        });
    }
    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(10);
    targets = pointers
}
criterion_main!(benches);

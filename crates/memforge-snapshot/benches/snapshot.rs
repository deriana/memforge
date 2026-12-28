//! Speed of writing, verifying and comparing snapshots in memory.
//!
//! `cargo bench -p memforge-snapshot`

#[path = "../../memforge-scanner/tests/common/mod.rs"]
mod common;

use std::time::Duration;

use common::FakeProcess;
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use memforge_core::{Control, ProcessMemory};
use memforge_snapshot::{CaptureOptions, CompareOptions, SnapshotReader, capture, compare};

const SIZE: usize = 64 << 20;

/// The benchmark's own file, followed by as many zeros.
fn sample() -> Vec<u8> {
    let file = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let mut data: Vec<u8> = file.iter().copied().cycle().take(SIZE / 2).collect();
    data.resize(SIZE, 0);
    data
}

fn snapshots(criterion: &mut Criterion) {
    let memory = FakeProcess::new().map(0x1_0000, sample());
    let regions = memory.regions().unwrap();
    let take = |compress| {
        let options = CaptureOptions {
            compress,
            ..CaptureOptions::default()
        };
        let mut file = Vec::with_capacity(SIZE + (1 << 20));
        capture(
            &memory,
            &regions,
            &options,
            &mut file,
            &mut Control::default(),
        )
        .unwrap();
        file
    };
    let mut group = criterion.benchmark_group("snapshot");
    group.throughput(Throughput::Bytes(SIZE as u64));
    for (name, compress) in [("raw", false), ("lz4", true)] {
        group.bench_function(format!("capture, {name}"), |bencher| {
            bencher.iter(|| take(compress));
        });
        let file = take(compress);
        println!(
            "{name}: {:.2} of the memory",
            file.len() as f64 / SIZE as f64
        );
        let open = || SnapshotReader::new(file.as_slice()).unwrap();
        group.bench_function(format!("verify, {name}"), |bencher| {
            bencher.iter(|| open().verify(&mut Control::default()).unwrap());
        });
        group.bench_function(format!("compare, {name}"), |bencher| {
            let options = CompareOptions::default();
            bencher.iter(|| compare(open(), open(), &options, &mut Control::default()).unwrap());
        });
    }
    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .sample_size(10)
        .warm_up_time(Duration::from_millis(200))
        .measurement_time(Duration::from_millis(1500));
    targets = snapshots
}
criterion_main!(benches);

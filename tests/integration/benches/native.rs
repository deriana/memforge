//! Speed of a scan that reads through the operating system, by chunk size.
//!
//! `cargo bench -p memforge-integration-tests`
//!
//! The benchmark attaches to itself and scans a buffer of its own.

use std::time::Duration;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use memforge_core::{AddressRange, MemoryAddress, MemoryPermissions, MemoryRegion, ProcessId};
use memforge_scanner::{
    Comparison, MemoryDataType, ScanControl, ScanOptions, ScanQuery, ScanSession, Value,
};

const SIZE: usize = 256 << 20;

fn chunk_sizes(criterion: &mut Criterion) {
    let buffer: Vec<u8> = (0..SIZE).map(|index| (index % 251) as u8).collect();
    let address = MemoryAddress::new(buffer.as_ptr().addr() as u64);
    let range = AddressRange::new(address, SIZE as u64).unwrap();
    let regions = [MemoryRegion::new(range, MemoryPermissions::READ_WRITE)];
    let memory = memforge_platform::native()
        .attach(ProcessId::new(std::process::id()))
        .unwrap();
    let query = ScanQuery::new(MemoryDataType::I32, Comparison::Exact(Value::I32(i32::MAX)));

    let mut group = criterion.benchmark_group("native scan");
    group.throughput(Throughput::Bytes(SIZE as u64));
    for threads in [1, rayon::current_num_threads()] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        for kib in [16, 64, 256, 1024, 4096] {
            let options = ScanOptions {
                chunk_size: kib << 10,
                ..ScanOptions::default()
            };
            let id = BenchmarkId::new(format!("{threads} threads"), format!("{kib} KiB"));
            group.bench_function(id, |bencher| {
                bencher.iter(|| {
                    pool.install(|| {
                        let control = &mut ScanControl::default();
                        ScanSession::start(memory.as_ref(), &regions, &query, &options, control)
                            .unwrap()
                            .count()
                    })
                });
            });
        }
    }
    group.finish();
    drop(buffer);
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .sample_size(10)
        .warm_up_time(Duration::from_millis(200))
        .measurement_time(Duration::from_millis(1000));
    targets = chunk_sizes
}
criterion_main!(benches);

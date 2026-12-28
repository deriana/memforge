//! Speed of scans by chunk size, and of writes, through the operating system.
//!
//! `cargo bench -p memforge-integration-tests`
//!
//! The benchmark attaches to itself and uses buffers of its own.

use std::hint::black_box;
use std::time::Duration;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use memforge_core::{
    AddressRange, Control, MemoryAddress, MemoryPermissions, MemoryRegion, ProcessId,
};
use memforge_memory::{WriteOptions, write};
use memforge_scanner::{Comparison, MemoryDataType, ScanOptions, ScanQuery, ScanSession, Value};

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
                        let control = &mut Control::default();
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

fn writing(criterion: &mut Criterion) {
    let mut buffer = vec![0u8; 1 << 20];
    let address = MemoryAddress::new(black_box(&mut buffer).as_ptr().addr() as u64);
    let memory = memforge_platform::native()
        .attach_writable(ProcessId::new(std::process::id()))
        .unwrap();
    let memory = memory.as_ref();
    let mut group = criterion.benchmark_group("write");
    for len in [4, 4096, 1 << 20] {
        let data = vec![1u8; len];
        group.bench_function(BenchmarkId::new("only the call", len), |bencher| {
            bencher.iter(|| memory.write(address, &data).unwrap());
        });
        // Checks the regions, reads the old value and reads the result back.
        group.bench_function(BenchmarkId::new("checked", len), |bencher| {
            bencher.iter(|| write(memory, address, &data, &WriteOptions::default()).unwrap());
        });
    }
    group.finish();
    black_box(&mut buffer);
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .sample_size(10)
        .warm_up_time(Duration::from_millis(200))
        .measurement_time(Duration::from_millis(1000));
    targets = chunk_sizes, writing
}
criterion_main!(benches);

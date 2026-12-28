//! Speed of the scanner itself, on memory that costs nothing to read.
//!
//! `cargo bench -p memforge-scanner`

#[path = "../tests/common/mod.rs"]
mod common;

use std::hint::black_box;
use std::time::Duration;

use common::FakeProcess;
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use memforge_core::ProcessMemory;
use memforge_scanner::{
    Comparison, MemoryDataType, Pattern, ScanControl, ScanOptions, ScanQuery, ScanSession, Value,
    find_patterns,
};

const SIZE: usize = 64 << 20;

/// Program code and data as it is found in memory: the benchmark's own file.
fn sample(len: usize) -> Vec<u8> {
    let file = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    file.iter().copied().cycle().take(len).collect()
}

fn start(memory: &FakeProcess, data_type: MemoryDataType, comparison: Comparison) -> ScanSession {
    ScanSession::start(
        memory,
        &memory.regions().unwrap(),
        &ScanQuery::new(data_type, comparison),
        &ScanOptions::default(),
        &mut ScanControl::default(),
    )
    .unwrap()
}

fn typed_scans(criterion: &mut Criterion) {
    let memory = FakeProcess::new().map(0x1_0000, sample(SIZE));
    let mut group = criterion.benchmark_group("first scan");
    group.throughput(Throughput::Bytes(SIZE as u64));
    for (name, data_type, comparison) in [
        (
            "u8 exact",
            MemoryDataType::U8,
            Comparison::Exact(Value::U8(0xA7)),
        ),
        (
            "i32 exact",
            MemoryDataType::I32,
            Comparison::Exact(Value::I32(123_456_789)),
        ),
        (
            "i64 exact",
            MemoryDataType::I64,
            Comparison::Exact(Value::I64(123_456_789)),
        ),
        (
            "f32 between",
            MemoryDataType::F32,
            Comparison::Between(Value::F32(99.5), Value::F32(100.5)),
        ),
        ("i32 unknown", MemoryDataType::I32, Comparison::Unknown),
    ] {
        group.bench_function(name, |bencher| {
            bencher.iter(|| start(&memory, data_type, comparison.clone()).count());
        });
    }
    group.bench_function("i32 exact, one thread", |bencher| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap();
        let comparison = Comparison::Exact(Value::I32(123_456_789));
        bencher.iter(|| {
            pool.install(|| start(&memory, MemoryDataType::I32, comparison.clone()).count())
        });
    });
    group.finish();

    let mut group = criterion.benchmark_group("next scan");
    for (name, first) in [
        ("from unknown", Comparison::Unknown),
        ("from a list", Comparison::GreaterThan(Value::I32(1 << 30))),
    ] {
        let session = start(&memory, MemoryDataType::I32, first);
        group.throughput(Throughput::Elements(session.count()));
        group.bench_function(name, |bencher| {
            bencher.iter_batched(
                || session.clone(),
                |mut session| {
                    session
                        .next(&memory, &Comparison::Unchanged, &mut ScanControl::default())
                        .unwrap();
                    session
                },
                criterion::BatchSize::PerIteration,
            );
        });
    }
    group.finish();
}

fn pattern_scan(criterion: &mut Criterion) {
    let memory = FakeProcess::new().map(0x1_0000, sample(SIZE));
    let regions = memory.regions().unwrap();
    let patterns: Vec<Pattern> = ["48 8B ?? ?? 89 45", "DE AD BE EF", "E8 ?? ?? ?? ?? C3"]
        .map(|text| text.parse().unwrap())
        .to_vec();
    let mut group = criterion.benchmark_group("pattern scan");
    group.throughput(Throughput::Bytes(SIZE as u64));
    for count in [1, 3] {
        group.bench_function(BenchmarkId::new("patterns", count), |bencher| {
            bencher.iter(|| {
                find_patterns(
                    &memory,
                    &regions,
                    &patterns[..count],
                    &ScanOptions::default(),
                    &mut ScanControl::default(),
                )
                .unwrap()
                .matches
                .len()
            });
        });
    }
    group.finish();
}

/// Positions of a pattern as `(value, is_known)`.
type Simple = Vec<(u8, bool)>;

fn matches(pattern: &Simple, data: &[u8]) -> bool {
    pattern
        .iter()
        .zip(data)
        .all(|((value, known), byte)| !known || value == byte)
}

/// Tests every offset.
fn every_offset(pattern: &Simple, data: &[u8]) -> usize {
    data.windows(pattern.len())
        .filter(|window| matches(pattern, window))
        .count()
}

/// Boyer-Moore-Horspool. A wildcard limits how far the search can skip.
fn horspool(pattern: &Simple, data: &[u8]) -> usize {
    let last = pattern.len() - 1;
    let wildcard = pattern[..last].iter().rposition(|(_, known)| !known);
    let mut skip = [wildcard.map_or(pattern.len(), |index| last - index); 256];
    for (index, (value, known)) in pattern[..last].iter().enumerate() {
        if *known && wildcard.is_none_or(|wildcard| index > wildcard) {
            skip[usize::from(*value)] = last - index;
        }
    }
    let (mut offset, mut count) = (0, 0);
    while let Some(window) = data.get(offset..offset + pattern.len()) {
        count += usize::from(matches(pattern, window));
        offset += skip[usize::from(window[last])];
    }
    count
}

/// Compares search algorithms on one thread. See ADR 0005.
fn pattern_algorithms(criterion: &mut Criterion) {
    let size = 8 << 20;
    let mut zeros = vec![0; size];
    zeros[size / 2..].copy_from_slice(&sample(size / 2));
    let data = [("code", sample(size)), ("half zeros", zeros)];
    let mut group = criterion.benchmark_group("pattern algorithm");
    group.throughput(Throughput::Bytes(size as u64));
    for (kind, data) in &data {
        for text in [
            "48 8B ?? ?? 89 45",
            "DE AD BE EF 12 34 56 78",
            "00 00 00 01",
        ] {
            let simple: Simple = text
                .split(' ')
                .map(|token| {
                    u8::from_str_radix(token, 16).map_or((0, false), |value| (value, true))
                })
                .collect();
            let pattern: Pattern = text.parse().unwrap();
            let anchored = |data: &[u8]| {
                let mut count = 0;
                pattern.find_in(data, |_| count += 1);
                count
            };
            let expected = every_offset(&simple, data);
            assert_eq!(horspool(&simple, data), expected);
            assert_eq!(anchored(data), expected);

            let mut bench = |name: &str, search: &dyn Fn(&[u8]) -> usize| {
                group.bench_function(
                    BenchmarkId::new(name, format!("{text}, {kind}")),
                    |bencher| {
                        bencher.iter(|| search(black_box(data)));
                    },
                );
            };
            bench("every offset", &|data| every_offset(&simple, data));
            bench("horspool", &|data| horspool(&simple, data));
            bench("memchr anchor", &anchored);
        }
    }
    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .sample_size(10)
        .warm_up_time(Duration::from_millis(200))
        .measurement_time(Duration::from_millis(800));
    targets = typed_scans, pattern_scan, pattern_algorithms
}
criterion_main!(benches);

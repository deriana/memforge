//! Behaviour of scans on an in-memory process.

mod common;

use common::FakeProcess;
use memforge_core::{CancellationToken, Control, Error, ProcessMemory, Progress, Result};
use memforge_scanner::{
    Comparison, MemoryDataType, Pattern, PatternScan, ScanOptions, ScanQuery, ScanSession, Value,
    find_patterns, read_results, write_results,
};
use proptest::prelude::*;

const CHUNK: usize = 0x100;

/// Small chunks, so that the tests cross many boundaries.
fn options() -> ScanOptions {
    ScanOptions {
        chunk_size: CHUNK,
        ..ScanOptions::default()
    }
}

fn i32_query(comparison: Comparison) -> ScanQuery {
    ScanQuery::new(MemoryDataType::I32, comparison)
}

fn exact(value: i32) -> Comparison {
    Comparison::Exact(Value::I32(value))
}

fn start(memory: &FakeProcess, query: ScanQuery) -> Result<ScanSession> {
    ScanSession::start(
        memory,
        &memory.regions()?,
        &query,
        &options(),
        &mut Control::default(),
    )
}

fn next(session: &mut ScanSession, memory: &FakeProcess, comparison: Comparison) -> Result<()> {
    session.next(memory, &comparison, &mut Control::default())
}

fn find(memory: &FakeProcess, patterns: &[&str], options: ScanOptions) -> PatternScan {
    let patterns: Vec<Pattern> = patterns.iter().map(|text| text.parse().unwrap()).collect();
    let regions = memory.regions().unwrap();
    find_patterns(
        memory,
        &regions,
        &patterns,
        &options,
        &mut Control::default(),
    )
    .unwrap()
}

fn addresses(session: &ScanSession) -> Vec<u64> {
    let addresses: Vec<u64> = session
        .results()
        .map(|result| result.address.get())
        .collect();
    assert_eq!(addresses.len() as u64, session.count());
    addresses
}

#[test]
fn each_scan_compares_with_the_one_before() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    memory.write(0x1010, &100i32.to_ne_bytes());
    memory.write(0x1100, &100i32.to_ne_bytes());
    let mut session = start(&memory, i32_query(exact(100))).unwrap();
    assert_eq!(addresses(&session), [0x1010, 0x1100]);

    memory.write(0x1100, &90i32.to_ne_bytes());
    next(&mut session, &memory, Comparison::Decreased).unwrap();
    assert_eq!(addresses(&session), [0x1100]);
    assert_eq!(session.results().next().unwrap().value, Value::I32(90));

    next(&mut session, &memory, Comparison::Unchanged).unwrap();
    assert_eq!(addresses(&session), [0x1100]);
    assert_eq!(session.stage(), 3);
}

#[test]
fn an_unknown_value_is_narrowed_down_without_losing_candidates() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    // Far fewer than the candidates. It must not apply to an unknown value.
    let options = ScanOptions {
        max_matches: 1,
        ..options()
    };
    let mut session = ScanSession::start(
        &memory,
        &memory.regions().unwrap(),
        &i32_query(Comparison::Unknown),
        &options,
        &mut Control::default(),
    )
    .unwrap();
    assert_eq!(session.count(), 0x400);

    memory.write(0x1200, &5i32.to_ne_bytes());
    next(&mut session, &memory, Comparison::Unchanged).unwrap();
    assert_eq!(session.count(), 0x3ff);
    assert!(!session.is_truncated());

    // A candidate that was dropped must not come back.
    memory.write(0x1200, &6i32.to_ne_bytes());
    memory.write(0x1300, &6i32.to_ne_bytes());
    memory.write(0x1304, &(-6i32).to_ne_bytes());
    next(&mut session, &memory, Comparison::Increased).unwrap();
    assert_eq!(addresses(&session), [0x1300]);
    next(&mut session, &memory, exact(6)).unwrap();
    assert_eq!(addresses(&session), [0x1300]);
}

#[test]
fn alignment_is_relative_to_address_zero() {
    let memory = FakeProcess::new().map(0x1002, vec![0; 0x100]);
    memory.write(0x1004, &77i32.to_ne_bytes());
    memory.write(0x1011, &77i32.to_ne_bytes());
    let mut query = i32_query(exact(77));
    assert_eq!(addresses(&start(&memory, query.clone()).unwrap()), [0x1004]);
    query.alignment = Some(1);
    assert_eq!(addresses(&start(&memory, query).unwrap()), [0x1004, 0x1011]);
}

#[test]
fn values_across_adjacent_regions_are_found() {
    let memory = FakeProcess::new()
        .map(0x1000, vec![0; 0x102])
        .map(0x1102, vec![0; 0x100]);
    memory.write(0x1100, &77i32.to_ne_bytes());
    let session = start(&memory, i32_query(exact(77))).unwrap();
    assert_eq!(addresses(&session), [0x1100]);
}

#[test]
fn memory_that_disappears_is_dropped() {
    for comparison in [Comparison::Unknown, exact(0)] {
        let memory = FakeProcess::new()
            .map(0x1000, vec![0; 0x1000])
            .map(0x5000, vec![0; 0x1000]);
        let mut session = start(&memory, i32_query(comparison)).unwrap();
        memory.unmap(0x1000);
        next(&mut session, &memory, Comparison::Unchanged).unwrap();
        assert_eq!(session.count(), 0x400);
        assert_eq!(addresses(&session)[0], 0x5000);
        assert!(session.statistics().bytes_unreadable >= 0x1000);
    }
}

#[test]
fn an_exit_is_an_error_and_keeps_the_results() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    let mut session = start(&memory, i32_query(exact(0))).unwrap();
    memory.exit();
    let error = next(&mut session, &memory, Comparison::Unchanged).unwrap_err();
    assert!(matches!(error, Error::ProcessExited(_)), "{error:?}");
    assert_eq!((session.count(), session.stage()), (0x400, 1));
    assert!(start(&memory, i32_query(exact(0))).is_err());
}

#[test]
fn a_reused_pid_is_refused() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    let mut session = start(&memory, i32_query(exact(0))).unwrap();
    let other = FakeProcess::with_start_time(2).map(0x1000, vec![0; 0x1000]);
    let error = next(&mut session, &other, exact(0)).unwrap_err();
    assert!(matches!(error, Error::ProcessMismatch { .. }), "{error:?}");
}

#[test]
fn limits_are_enforced_and_reported() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    let regions = memory.regions().unwrap();
    let start = |query, options: ScanOptions| {
        ScanSession::start(&memory, &regions, &query, &options, &mut Control::default())
    };
    let few = ScanOptions {
        max_matches: 10,
        ..options()
    };
    let session = start(i32_query(exact(0)), few.clone()).unwrap();
    assert!(session.is_truncated());
    assert_eq!(addresses(&session).last(), Some(&0x1024));
    let scan = find(&memory, &["00 00"], few);
    assert!(scan.truncated);
    assert_eq!(scan.matches.len(), 10);

    let small = ScanOptions {
        max_unknown_bytes: 0xfff,
        ..options()
    };
    let error = start(i32_query(Comparison::Unknown), small).unwrap_err();
    assert!(matches!(error, Error::LimitExceeded(_)), "{error:?}");
}

#[test]
fn invalid_requests_are_rejected() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    assert!(start(&memory, i32_query(Comparison::Changed)).is_err());
    let mut unaligned = i32_query(exact(1));
    unaligned.alignment = Some(0);
    assert!(start(&memory, unaligned).is_err());
    assert!(start(&FakeProcess::new(), i32_query(exact(1))).is_err());

    let mut session = start(&memory, i32_query(exact(1))).unwrap();
    assert!(next(&mut session, &memory, Comparison::Unknown).is_err());
    // No results are not an error.
    next(&mut session, &memory, exact(2)).unwrap();
    assert_eq!(session.count(), 0);
}

#[test]
fn progress_grows_until_it_is_complete() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x20_0000]);
    let regions = memory.regions().unwrap();
    for comparison in [exact(0), Comparison::Unknown] {
        let mut reports: Vec<Progress> = Vec::new();
        let mut record = |progress| reports.push(progress);
        let mut session = ScanSession::start(
            &memory,
            &regions,
            &i32_query(comparison),
            &options(),
            &mut Control::default().with_progress(&mut record),
        )
        .unwrap();
        let first_scan = std::mem::take(&mut reports);
        let mut record = |progress| reports.push(progress);
        session
            .next(
                &memory,
                &Comparison::Unchanged,
                &mut Control::default().with_progress(&mut record),
            )
            .unwrap();
        for reports in [first_scan, reports] {
            assert!(!reports.is_empty());
            assert!(reports.is_sorted_by_key(|report| (report.completed, report.found)));
            let last = reports.last().unwrap();
            assert_eq!(last.completed, last.total);
            assert_eq!(last.found, 0x8_0000);
        }
    }
}

#[test]
fn cancelling_stops_early_and_keeps_the_results() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x100_0000]);
    let regions = memory.regions().unwrap();
    let token = CancellationToken::new();
    let mut reports = 0;
    let mut cancel = |_| {
        reports += 1;
        token.cancel();
    };
    let error = ScanSession::start(
        &memory,
        &regions,
        &i32_query(exact(1)),
        &options(),
        &mut Control::new(token.clone()).with_progress(&mut cancel),
    )
    .unwrap_err();
    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert_eq!(reports, 1);

    let mut session = start(&memory, i32_query(Comparison::Unknown)).unwrap();
    let count = session.count();
    let error = session
        .next(
            &memory,
            &Comparison::Changed,
            &mut Control::new(token.clone()),
        )
        .unwrap_err();
    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert_eq!((session.count(), session.stage()), (count, 1));

    let pattern = Pattern::exact(&[1]).unwrap();
    let mut control = Control::new(token);
    let result = find_patterns(&memory, &regions, &[pattern], &options(), &mut control);
    assert!(matches!(result, Err(Error::Cancelled)));
}

#[test]
fn several_patterns_are_found_in_one_pass() {
    let memory = FakeProcess::new()
        .map(0x1000, vec![0; 0x400])
        .map(0x1400, vec![0; 0x400]);
    let boundary = 0x1000 + CHUNK as u64;
    memory.write(boundary - 2, &[0xDE, 0xAD, 0xBE, 0xEF]);
    // Across the border of the two regions.
    memory.write(0x13ff, &[0xDE, 0xAD]);
    let scan = find(&memory, &["DE AD ?? EF", "DE AD", "BE"], options());
    let found: Vec<_> = scan
        .matches
        .iter()
        .map(|found| (found.address.get(), found.region_offset, found.pattern))
        .collect();
    assert_eq!(
        found,
        [
            (boundary - 2, 0xfe, 0),
            (boundary - 2, 0xfe, 1),
            (boundary, 0x100, 2),
            (0x13ff, 0x3ff, 1),
        ]
    );
    assert_eq!(scan.statistics.bytes_read, 0x800);
}

#[test]
fn byte_arrays_can_be_refined() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    memory.write(0x1101, &[1, 2, 3]);
    memory.write(0x1201, &[1, 9, 3]);
    let query = ScanQuery::new(
        MemoryDataType::Bytes,
        Comparison::Matches("01 ?? 03".parse().unwrap()),
    );
    let mut session = start(&memory, query).unwrap();
    assert_eq!(addresses(&session), [0x1101, 0x1201]);
    memory.write(0x1102, &[7]);
    next(&mut session, &memory, Comparison::Changed).unwrap();
    let results: Vec<_> = session.results().collect();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].value, Value::Bytes(vec![1, 7, 3]));
}

#[test]
fn candidates_far_apart_are_read_in_parts() {
    // One candidate per page, over more memory than a single call reads.
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x20_0000]);
    for page in 0..0x200 {
        memory.write(0x1000 + page * 0x1000, &7i32.to_ne_bytes());
    }
    let mut session = start(&memory, i32_query(exact(7))).unwrap();
    assert_eq!(session.count(), 0x200);
    memory.write(0x1000 + 0x100 * 0x1000, &8i32.to_ne_bytes());
    next(&mut session, &memory, Comparison::Unchanged).unwrap();
    assert_eq!(session.count(), 0x1ff);
}

#[test]
fn a_change_by_a_known_amount_is_followed() {
    for first in [Comparison::Unknown, exact(100)] {
        let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
        for address in [0x1010, 0x1100, 0x1200] {
            memory.write(address, &100i32.to_ne_bytes());
        }
        let mut session = start(&memory, i32_query(first)).unwrap();
        memory.write(0x1100, &95i32.to_ne_bytes());
        memory.write(0x1200, &94i32.to_ne_bytes());
        let by = |text| Comparison::parse(MemoryDataType::I32, text).unwrap();
        next(&mut session, &memory, by("decreased by 5 +- 1")).unwrap();
        assert_eq!(addresses(&session), [0x1100, 0x1200]);
        memory.write(0x1100, &105i32.to_ne_bytes());
        next(&mut session, &memory, by("increased by 10")).unwrap();
        assert_eq!(addresses(&session), [0x1100]);
    }
}

fn saved(session: &ScanSession) -> String {
    let mut file = Vec::new();
    write_results(session, &mut file).unwrap();
    String::from_utf8(file).unwrap()
}

#[test]
fn a_scan_goes_on_with_saved_results() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x1000]);
    memory.write(0x1010, &100i32.to_ne_bytes());
    memory.write(0x1100, &100i32.to_ne_bytes());
    let session = start(&memory, i32_query(exact(100))).unwrap();
    let file = saved(&session);
    assert_eq!(
        file,
        "memforge scan results 1\nprocess 7 1 fake\ntype i32\nscans 1\ncomplete yes\n\
         results 2\n0x000000001010 100\n0x000000001100 100\n"
    );

    for file in [file.clone(), file.replace('\n', "\r\n")] {
        let mut session = read_results(file.as_bytes()).unwrap();
        memory.write(0x1100, &100i32.to_ne_bytes());
        assert_eq!(addresses(&session), [0x1010, 0x1100]);
        memory.write(0x1100, &90i32.to_ne_bytes());
        next(&mut session, &memory, Comparison::Decreased).unwrap();
        assert_eq!((addresses(&session), session.stage()), (vec![0x1100], 2));

        let other = FakeProcess::with_start_time(2).map(0x1000, vec![0; 0x1000]);
        let error = session.check_process(&other).unwrap_err();
        assert!(matches!(error, Error::ProcessMismatch { .. }), "{error:?}");
    }
}

#[test]
fn saved_results_keep_every_bit() {
    let memory = FakeProcess::new().map(0x1000, vec![0; 0x40]);
    // Two values that are not numbers, a negative zero and a fraction.
    memory.write(0x1000, &0x7fc0_0001u32.to_ne_bytes());
    memory.write(0x1004, &0xffc0_0002u32.to_ne_bytes());
    memory.write(0x1008, &(-0f32).to_ne_bytes());
    memory.write(0x100c, &0.1f32.to_ne_bytes());
    let query = ScanQuery::new(MemoryDataType::F32, Comparison::Unknown);
    let session = start(&memory, query).unwrap();
    let mut loaded = read_results(saved(&session).as_bytes()).unwrap();
    next(&mut loaded, &memory, Comparison::Unchanged).unwrap();
    assert_eq!(loaded.count(), 16);

    let query = ScanQuery::new(
        MemoryDataType::Bytes,
        Comparison::Matches("cd cc cc 3?".parse().unwrap()),
    );
    let session = start(&memory, query).unwrap();
    let loaded = read_results(saved(&session).as_bytes()).unwrap();
    assert_eq!(
        loaded.results().collect::<Vec<_>>(),
        session.results().collect::<Vec<_>>()
    );
    assert_eq!(loaded.count(), 1);
}

#[test]
fn damaged_results_are_refused() {
    let head = "memforge scan results 1\nprocess 7 1 a b\ntype i32\nscans 1\ncomplete yes\n";
    let good = format!("{head}results 1\n0x1000 5\n");
    assert_eq!(read_results(good.as_bytes()).unwrap().process().name, "a b");
    let bytes = good
        .replace("type i32", "type bytes 2")
        .replace(" 5\n", " 05 06\n");
    assert!(read_results(bytes.as_bytes()).is_ok());
    for (from, to) in [
        ("results 1\n0", "results 1 0"),
        ("memforge scan results 1", "memforge scan results 2"),
        ("process 7 1 a b", "process 7"),
        ("process 7", "process -7"),
        ("type i32", "type bytes"),
        ("type i32", "type bytes 0"),
        ("type i32", "type bytes 99999"),
        ("type i32", "type bytes 2"),
        ("complete yes", "complete maybe"),
        ("\nresults 1\n", "\nresults 2\n"),
        ("\nresults 1\n", "\nresults 0\n"),
        ("\nresults 1\n", "\nresults 99999999999\n"),
        ("\nresults 1\n", "\nresults 2\n0x1000 5\n"),
        ("0x1000 5", "0x1000"),
        ("0x1000 5", "0x1000 five"),
        ("0x1000 5", "0xfffffffffffffffe 5"),
        ("0x1000 5\n", "0x1000 5"),
    ] {
        let file = good.replace(from, to);
        assert_ne!(file, good);
        assert!(read_results(file.as_bytes()).is_err(), "{file}");
    }
    // No line end at all.
    assert!(read_results(&vec![b'a'; 1 << 20][..]).is_err());
    assert!(read_results(&b"\xff\xfe\n"[..]).is_err());
}

/// Mappings of a few pages with gaps, holding small numbers.
fn layout() -> impl Strategy<Value = Vec<(u64, Vec<u8>)>> {
    let mapping = (0u64..3, 1usize..0x900);
    prop::collection::vec(mapping, 1..4).prop_flat_map(|mappings| {
        let mut base = 0x1_0000;
        let mappings: Vec<_> = mappings
            .into_iter()
            .map(|(gap, len)| {
                let start = base + gap * 0x1000;
                base = (start + len as u64).next_multiple_of(0x1000);
                prop::collection::vec(0u8..3, len).prop_map(move |data| (start, data))
            })
            .collect();
        mappings
    })
}

fn process(layout: &[(u64, Vec<u8>)]) -> FakeProcess {
    layout
        .iter()
        .fold(FakeProcess::new(), |process, (base, data)| {
            process.map(*base, data.clone())
        })
}

/// Reads two bytes without the scanner. Mappings never touch in `layout`
/// unless one ends on a page border.
fn value_at(memory: &FakeProcess, address: u64) -> Option<u16> {
    let mut bytes = [0; 2];
    let read = memory.read(memforge_core::MemoryAddress::new(address), &mut bytes);
    (read.ok()? == 2).then(|| u16::from_ne_bytes(bytes))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A file is refused or understood, whatever it holds.
    #[test]
    fn changed_results_do_no_harm(
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..4),
        end in any::<prop::sample::Index>(),
    ) {
        let mut file = b"memforge scan results 1\nprocess 7 1 a\ntype i32\nscans 1\n\
            complete yes\nresults 2\n0x1000 5\n0x1004 6\n".to_vec();
        for (position, byte) in changes {
            *position.get_mut(&mut file) = byte;
        }
        file.truncate(end.index(file.len() * 2).max(1));
        if let Ok(session) = read_results(&file[..]) {
            prop_assert_eq!(session.results().count() as u64, session.count());
        }
    }

    /// Compares two stages with testing every address by itself, both for a
    /// list of candidates and for an unknown value.
    #[test]
    fn scans_agree_with_testing_every_address(
        before in layout(),
        seed in any::<u64>(),
        alignment in 1u64..5,
        chunk_size in 1usize..0x300,
        relative in prop::sample::select(vec![
            Comparison::Increased,
            Comparison::Decreased,
            Comparison::Changed,
            Comparison::Unchanged,
            Comparison::AtMost(Value::U16(0x0101)),
        ]),
        first in prop::sample::select(vec![
            Comparison::Unknown,
            Comparison::GreaterThan(Value::U16(0x0100)),
        ]),
    ) {
        // Change roughly a quarter of the bytes and drop the last mapping's end.
        let mut after = before.clone();
        let mut state = seed | 1;
        for (_, data) in &mut after {
            for byte in data {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                if state >> 62 == 0 {
                    *byte = (state >> 40) as u8 % 3;
                }
            }
        }
        let last = after.last_mut().unwrap();
        last.1.truncate(last.1.len().div_ceil(2));
        let (before, after) = (process(&before), process(&after));

        let query = ScanQuery {
            alignment: Some(alignment),
            ..ScanQuery::new(MemoryDataType::U16, first.clone())
        };
        let options = ScanOptions { chunk_size, ..ScanOptions::default() };
        let control = &mut Control::default();
        let regions = before.regions().unwrap();
        let mut session =
            ScanSession::start(&before, &regions, &query, &options, control).unwrap();

        let all = 0x1_0000u64..0x1_0000 + 0x1000 * 12;
        let candidates: Vec<u64> = all
            .filter(|address| address % alignment == 0)
            .filter(|address| value_at(&before, *address).is_some_and(|value| {
                first == Comparison::Unknown || value > 0x0100
            }))
            .collect();
        prop_assert_eq!(addresses(&session), candidates.clone());

        session.next(&after, &relative, control).unwrap();
        let expected: Vec<u64> = candidates
            .into_iter()
            .filter(|address| {
                let old = value_at(&before, *address).unwrap();
                value_at(&after, *address).is_some_and(|new| match relative {
                    Comparison::Increased => new > old,
                    Comparison::Decreased => new < old,
                    Comparison::Changed => new != old,
                    Comparison::Unchanged => new == old,
                    _ => new <= 0x0101,
                })
            })
            .collect();
        prop_assert_eq!(addresses(&session), expected);
    }
}

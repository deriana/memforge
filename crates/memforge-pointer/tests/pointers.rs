//! Finds and follows paths in a program in memory.

mod common;

use common::{HEAP, LIBRARY, MODULE, Program};
use memforge_core::{
    CancellationToken, Control, Error, MemoryAddress, ProcessArchitecture, Result,
};
use memforge_pointer::{
    Broken, Layout, PointerPath, PointerScan, PointerScanOptions, Resolution, check, scan, targets,
};
use proptest::prelude::*;

const TARGET: u64 = HEAP + 0x2018;

fn scan_with(program: &Program, options: &PointerScanOptions) -> Result<PointerScan> {
    scan(
        program,
        &program.layout(),
        &program.regions(),
        MemoryAddress::new(TARGET),
        options,
        &mut Control::default(),
    )
}

fn texts(found: &PointerScan) -> Vec<String> {
    found.paths.iter().map(ToString::to_string).collect()
}

fn paths(program: &Program, options: &PointerScanOptions) -> Vec<String> {
    texts(&scan_with(program, options).unwrap())
}

fn resolve(program: &Program, path: &str) -> Resolution {
    let path: PointerPath = path.parse().unwrap();
    program.layout().resolve(program, &path).unwrap()
}

/// Game.exe+0x1040 -> object, object+0x20 -> part, part+0x18 is the target.
fn chain() -> Program {
    let program = Program::new(0x1_0000);
    program.pointer(MODULE + 0x1040, HEAP + 0x8000);
    program.pointer(HEAP + 0x8020, HEAP + 0x2000);
    program
}

#[test]
fn a_path_is_found_and_survives_a_restart() {
    let program = chain();
    let found = scan_with(&program, &PointerScanOptions::default()).unwrap();
    assert_eq!(texts(&found), ["Game.exe+0x1040,0x20,0x18"]);
    assert!(!found.truncated);
    assert_eq!(found.pointers, 2);

    let (module, heap) = (0x7ff6_0000_0000, 0x2_0000_0000);
    let restarted = Program::at(module, heap, 0x1_0000);
    restarted.pointer(module + 0x1040, heap + 0x500);
    restarted.pointer(heap + 0x520, heap + 0x9000);
    let layout = restarted.layout();
    let control = &mut Control::default();
    let resolutions = check(&restarted, &layout, &found.paths, control).unwrap();
    let steps = [module + 0x1040, heap + 0x520, heap + 0x9018].map(MemoryAddress::new);
    assert_eq!(resolutions[0].steps, steps);
    assert_eq!(targets(&resolutions), [(steps[2], 1)]);
}

#[test]
fn depth_and_offsets_are_limited() {
    let program = chain();
    let options = |max_depth, max_offset| PointerScanOptions {
        max_depth,
        max_offset,
        ..PointerScanOptions::default()
    };
    assert_eq!(paths(&program, &options(2, 0x20)).len(), 1);
    assert!(paths(&program, &options(1, 0x20)).is_empty());
    assert!(paths(&program, &options(2, 0x1f)).is_empty());
    for (depth, offset) in [(0, 1), (11, 1), (1, u64::MAX)] {
        assert!(scan_with(&program, &options(depth, offset)).is_err());
    }

    // The pointer is behind the target.
    program.pointer(MODULE + 0x1100, TARGET + 0x10);
    let options = PointerScanOptions {
        max_negative_offset: 0x10,
        ..options(1, 0)
    };
    assert_eq!(paths(&program, &options), ["Game.exe+0x1100,-0x10"]);
}

#[test]
fn all_ways_are_found_but_no_cycles() {
    let program = chain();
    // Two pointers next to the target, and one in a circle.
    program.pointer(HEAP + 0x8028, HEAP + 0x2010);
    program.pointer(HEAP + 0x2000, HEAP + 0x2000);
    program.pointer(HEAP + 0x2008, HEAP + 0x8000);
    program.pointer(LIBRARY + 0x10, HEAP + 0x2000);
    let all = paths(&program, &PointerScanOptions::default());
    assert_eq!(
        all,
        [
            "other.so+0x10,0x18",
            "Game.exe+0x1040,0x20,0x18",
            "Game.exe+0x1040,0x28,0x8",
            // The same base again, over other pointers.
            "other.so+0x10,0x0,0x18",
            "other.so+0x10,0x8,0x20,0x18",
            "other.so+0x10,0x8,0x28,0x8",
        ]
    );
    let options = PointerScanOptions {
        module: Some("game".into()),
        ..PointerScanOptions::default()
    };
    assert_eq!(paths(&program, &options), all[1..3]);
}

#[test]
fn a_short_path_does_not_hide_a_longer_one() {
    let program = Program::new(0x1_0000);
    // The object happens to be shortly before the target.
    program.pointer(MODULE + 0x1040, HEAP + 0x1f00);
    program.pointer(HEAP + 0x1f20, HEAP + 0x2000);
    assert_eq!(
        paths(&program, &PointerScanOptions::default()),
        ["Game.exe+0x1040,0x118", "Game.exe+0x1040,0x20,0x18"]
    );
}

#[test]
fn limits_are_reported() {
    let program = chain();
    for index in 0..300 {
        program.pointer(MODULE + 0x1200 + index * 8, HEAP + 0x2000);
    }
    let limited = |max_paths, max_links, max_pointers| PointerScanOptions {
        max_paths,
        max_links,
        max_pointers,
        ..PointerScanOptions::default()
    };
    let found = scan_with(&program, &limited(10, 1000, 1000)).unwrap();
    assert_eq!((found.paths.len(), found.truncated), (10, true));
    let found = scan_with(&program, &limited(1000, 50, 1000)).unwrap();
    assert_eq!((found.paths.len(), found.truncated), (50, true));
    let error = scan_with(&program, &limited(1000, 1000, 100)).unwrap_err();
    assert!(matches!(error, Error::LimitExceeded(_)), "{error}");
}

#[test]
fn a_target_in_a_module_needs_no_pointer() {
    let program = chain();
    let found = scan(
        &program,
        &program.layout(),
        &program.regions(),
        MemoryAddress::new(MODULE + 0x1500),
        &PointerScanOptions::default(),
        &mut Control::default(),
    );
    assert_eq!(texts(&found.unwrap()), ["Game.exe+0x1500"]);
    let target = resolve(&program, "game.EXE+0x1500").target();
    assert_eq!(target, Some(MemoryAddress::new(MODULE + 0x1500)));
}

#[test]
fn pointers_can_have_32_bits() {
    let program = Program::new(0x1_0000).with_architecture(Some(ProcessArchitecture::X86));
    program.write(MODULE + 0x1044, &(HEAP as u32 + 0x2000).to_ne_bytes());
    let found = paths(&program, &PointerScanOptions::default());
    assert_eq!(found, ["Game.exe+0x1044,0x18"]);

    let unknown = Program::new(0x1000).with_architecture(None);
    let error = Layout::new(&unknown).unwrap_err();
    assert!(error.to_string().contains("architecture"), "{error}");
}

#[test]
fn targets_are_ordered_by_frequency() {
    let to = |address: u64| Resolution {
        steps: vec![MemoryAddress::new(address)],
        broken: None,
    };
    let broken = Resolution {
        broken: Some(Broken::Outside),
        ..to(9)
    };
    let all = [to(5), to(7), broken, to(7), to(3)];
    let expected = [(7, 2), (3, 1), (5, 1)].map(|(at, count)| (MemoryAddress::new(at), count));
    assert_eq!(targets(&all), expected);
}

#[test]
fn broken_paths_say_why() {
    let program = chain();
    let address = MemoryAddress::new;
    program.pointer(MODULE + 0x1050, 0x1234);
    for (path, steps, broken) in [
        ("none.exe+0x10,0x0", 0, Broken::ModuleMissing),
        ("Game.exe+0xffffffffffffffff,0x0", 0, Broken::Outside),
        (
            "Game.exe+0x90000,0x0",
            1,
            Broken::Unreadable(address(MODULE + 0x9_0000)),
        ),
        (
            "Game.exe+0x1050,0x0",
            1,
            Broken::NotAPointer(address(MODULE + 0x1050)),
        ),
        ("Game.exe+0x1040,0x7fffffffffffffff", 1, Broken::Outside),
        ("Game.exe+0x1040,-0x7fffffffffffffff", 1, Broken::Outside),
        ("Game.exe+0x1040,0x8000", 1, Broken::Outside),
        // The next pointer would continue in memory that is not there.
        (
            "Game.exe+0x1040,0x7ffc,0x0",
            2,
            Broken::Unreadable(address(HEAP + 0xfffc)),
        ),
    ] {
        let resolution = resolve(&program, path);
        assert_eq!(resolution.broken, Some(broken), "{path}");
        assert_eq!(resolution.steps.len(), steps, "{path}");
        assert_eq!(resolution.target(), None);
    }
    program.exit();
    let path = "0x401040,0x0".parse().unwrap();
    let error = program.layout().resolve(&program, &path).unwrap_err();
    assert!(matches!(error, Error::ProcessExited(_)), "{error}");
}

#[test]
fn modules_with_the_same_name_are_no_base() {
    let mut program = chain();
    program.names[1].1 = "/other/game.exe";
    assert!(paths(&program, &PointerScanOptions::default()).is_empty());
    let resolution = resolve(&program, "Game.exe+0x1040,0x0");
    assert_eq!(resolution.broken, Some(Broken::ModuleAmbiguous));
}

#[test]
fn variables_after_a_module_belong_to_it_on_linux() {
    let library = LIBRARY + 0x1000;
    for (name, expected) in [("/lib/a.so", true), ("C:\\a.dll", false)] {
        let mut program = Program::at(LIBRARY - 0x2000, library, 0x1000);
        program.names = vec![(LIBRARY, name)];
        // The heap of this program begins where the library ends.
        program.pointer(library + 0x10, LIBRARY - 0x1000);
        let target = MemoryAddress::new(LIBRARY - 0xff0);
        let found = scan(
            &program,
            &program.layout(),
            &program.regions(),
            target,
            &PointerScanOptions::default(),
            &mut Control::default(),
        );
        let found = texts(&found.unwrap());
        assert_eq!(found == ["a.so+0x1010,0x10"], expected, "{found:?}");
    }
}

#[test]
fn a_module_without_its_start_is_no_base() {
    let program = chain();
    let path: PointerPath = "Game.exe+0x1040,0x20".parse().unwrap();
    let broken = || {
        let layout = Layout::of_part(&program).unwrap();
        layout.resolve(&program, &path).unwrap().broken
    };
    assert_eq!(broken(), None);
    program.write(MODULE, &[0, 0]);
    assert_eq!(broken(), Some(Broken::ModuleMissing));
}

#[test]
fn a_scan_can_be_cancelled() {
    let program = chain();
    let token = CancellationToken::new();
    token.cancel();
    let result = scan(
        &program,
        &program.layout(),
        &program.regions(),
        MemoryAddress::new(TARGET),
        &PointerScanOptions::default(),
        &mut Control::new(token),
    );
    assert!(matches!(result, Err(Error::Cancelled)));
    // Nothing is mapped there.
    let missing = scan(
        &program,
        &program.layout(),
        &program.regions(),
        MemoryAddress::new(0x10),
        &PointerScanOptions::default(),
        &mut Control::default(),
    );
    assert!(matches!(missing, Err(Error::Unreadable(_))));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Compares the search with trying every way forwards.
    #[test]
    fn short_paths_match_a_simple_search(
        module in prop::collection::vec(0u64..64, 4),
        heap in prop::collection::vec(0u64..64, 64),
        target in 0u64..64,
    ) {
        let program = Program::new(0x1000);
        let place = |slot: u64| HEAP + slot * 8;
        for (slot, to) in (0..).zip(&heap) {
            program.pointer(place(slot), place(*to));
        }
        for (slot, to) in (0..).zip(&module) {
            program.pointer(MODULE + 0x1000 + slot * 8, place(*to));
        }
        let options = PointerScanOptions {
            max_depth: 2,
            max_offset: 16,
            ..PointerScanOptions::default()
        };
        let goal = MemoryAddress::new(place(target));
        let control = &mut Control::default();
        let found = scan(
            &program, &program.layout(), &program.regions(), goal, &options, control,
        ).unwrap();

        let mut expected = Vec::new();
        for (slot, to) in (0u64..).zip(&module) {
            let base = 0x1000 + slot * 8;
            let direct = |from: u64| (from..from + 3).contains(&target);
            if direct(*to) {
                expected.push(format!("Game.exe+{base:#x},{:#x}", (target - to) * 8));
            }
            for step in 0..3 {
                let next = to + step;
                // A way back to the target itself is a detour.
                let Some(after) = heap.get(next as usize).filter(|_| next != target) else {
                    continue;
                };
                if direct(*after) {
                    let last = (target - after) * 8;
                    expected.push(format!("Game.exe+{base:#x},{:#x},{last:#x}", step * 8));
                }
            }
        }
        let mut found = texts(&found);
        found.sort();
        expected.sort();
        prop_assert_eq!(found, expected);
    }
}

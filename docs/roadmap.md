# Roadmap and status

The phases come from section 12 of the [PRD](PRD.md). They are done in order,
and each one is finished before the next starts.

| Phase | Content | Status |
|---|---|---|
| 0 | Architecture research | Done |
| 1 | Repository foundation | Done, except a first CI run |
| 2 | Core domain | Done |
| 3 | Native backends | Windows and Linux done, macOS untested |
| 4 | Scanner engine | **Next**, prototype exists |
| 5 | Snapshot engine | Not started, prototype exists |
| 6 | CLI | Not started |
| 7 | TUI | Not started |
| 8 | Stabilization and v0.1.0 | Not started |

[Platform support](platform-support.md) lists exactly what was tested where.

## Open points

- **Section 3.3 of the PRD is incomplete.** Its end is missing from the source.
  It has to be filled in, or knowingly left out, before phase 4.
- **The macOS backend has never run.** It compiles, but it needs a Mac or a CI
  runner before it can be called supported.
- **CI has never run**, because the repository has not been pushed.
- **BSD has no backend**, as decided in
  [ADR 0004](adr/0004-no-bsd-backend-yet.md). Android compiles but is untested.
- **Process monitoring** (section 3.6 of the PRD) is not assigned to a phase.
  The backends already detect that a process exited or that its pid was reused.
- **Scan and snapshot types** (`MemoryDataType`, `ScanQuery`, `ScanResult`,
  `ScanStatistics`, `SnapshotMetadata`) are listed as shared models in section
  4.3 of the PRD. They are added in phases 4 and 5 together with the code that
  uses them.
- **The release workflow** is part of phase 8.

## Prototype

The branch `wip/scanner-snapshot` holds a scanner, snapshot and export
prototype with unit tests. It was written before the phase order was set and
uses older types. It is a source of ideas and test cases for phases 4 to 6 and
is not meant to be merged. It lacks cancellation, progress reporting, snapshot
metadata and an integrity hash.

## Next: phase 4

1. Typed values, comparisons and byte patterns in `memforge-scanner`.
2. First and next scans, with cancellation and progress.
3. Benchmarks before any optimisation beyond simple chunked reading.
4. Tests against the fixture process on Windows and Linux.

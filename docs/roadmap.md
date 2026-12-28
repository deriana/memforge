# Roadmap and status

The phases come from section 12 of the [PRD](PRD.md). They are done in order,
and each one is finished before the next starts.

| Phase | Content | Status |
|---|---|---|
| 0 | Architecture research | Done |
| 1 | Repository foundation | Done, except a first CI run |
| 2 | Core domain | Done |
| 3 | Native backends | Windows and Linux done, macOS untested |
| 4 | Scanner engine | Done |
| 5 | Snapshot engine | Done |
| 6 | CLI | Done |
| 7 | TUI | Done |
| 8 | Stabilization and v0.1.0 | Prepared, not released |

[Platform support](platform-support.md) lists exactly what was tested where.

## Open points

- **Section 3.3 of the PRD is incomplete.** Its end is missing from the source.
  Phase 4 covers the data types and comparisons that the section lists. If the
  missing part asks for more, the scanner has to be extended.
- **The macOS backend has never run.** It compiles, but it needs a Mac or a CI
  runner before it can be called supported.
- **CI has never run**, because the repository has not been pushed.
- **BSD has no backend**, as decided in
  [ADR 0004](adr/0004-no-bsd-backend-yet.md). Android compiles but is untested.
- **Scan types** (`MemoryDataType`, `ScanQuery`, `ScanResult`, `ScanStatistics`)
  are listed as shared models in section 4.3 of the PRD. They live in
  `memforge-scanner`, and `SnapshotMetadata` in `memforge-snapshot`, since
  nothing below them needs these types.
- **Benchmarks** were only run on one Windows machine, see
  [performance](performance.md).
- **The release workflow has never run.**
- **The terminal interface** was tried in a real terminal on Linux only. On
  Windows its tests pass, but they draw to memory.

## Prototype

The branch `wip/scanner-snapshot` holds a scanner, snapshot and export
prototype with unit tests. It was written before the phase order was set and
uses older types. Phases 4 to 6 replaced it, so it can be deleted.

## Acceptance criteria of v0.1.0

From section 13 of the PRD:

| # | Criterion | Status |
|---|---|---|
| 1 | Backends for Windows, Linux and macOS | Written; macOS has never run |
| 2 | Core compiles without OS APIs | Met |
| 3 | Process enumeration on verified platforms | Met on Windows and Linux |
| 4 | Memory region inspection | Met on Windows and Linux |
| 5 | Reads of a controlled fixture | Met on Windows and Linux |
| 6 | Typed scans return correct addresses | Met |
| 7 | First and next scans | Met |
| 8 | Patterns with wildcards | Met |
| 9 | Snapshot creation and comparison | Met |
| 10 | Bounded memory for large scans | Met, see [ADR 0005](adr/0005-scanner-algorithms.md) |
| 11 | Scan cancellation | Met |
| 12 | Actionable errors in the CLI | Met |
| 13 | Responsive TUI | Met in tests |
| 14 | Accurate capability reporting | Met on Windows and Linux |
| 15 | CI validates all available targets | **Open**, CI has never run |
| 16 | Documentation claims nothing unimplemented | Met as far as reviewed |

## Before the release

1. Push the repository and let CI pass, above all on macOS.
2. Update [platform support](platform-support.md) with the results.
3. Set the date in the [changelog](../CHANGELOG.md) and the supported version in
   the [security policy](../SECURITY.md).
4. Push the tag `v0.1.0`. The release workflow creates a draft to check and
   publish.

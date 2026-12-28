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
| 7 | TUI | **Next** |
| 8 | Stabilization and v0.1.0 | Not started |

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
- **Benchmarks** were only run on one Windows machine. CPU utilisation and
  allocation counts, which section 8.2 of the PRD mentions, were not measured.
- **The release workflow** is part of phase 8.

## Prototype

The branch `wip/scanner-snapshot` holds a scanner, snapshot and export
prototype with unit tests. It was written before the phase order was set and
uses older types. It is a source of ideas and
is not meant to be merged. Phases 4 to 6 replaced it, so it can be deleted.

## Next: phase 7

1. Navigation between processes, memory, scanner, snapshots, capabilities and
   settings.
2. All work in the background, so that the interface always responds.
3. Tests that draw to memory instead of a terminal.

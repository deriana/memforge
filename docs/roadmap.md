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
| 5 | Snapshot engine | **Next**, prototype exists |
| 6 | CLI | Not started |
| 7 | TUI | Not started |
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
- **Process monitoring** (section 3.6 of the PRD) is not assigned to a phase.
  The backends already detect that a process exited or that its pid was reused.
- **Scan types** (`MemoryDataType`, `ScanQuery`, `ScanResult`, `ScanStatistics`)
  are listed as shared models in section 4.3 of the PRD. They live in
  `memforge-scanner`, since nothing below it needs them. `SnapshotMetadata`
  follows in phase 5.
- **Benchmarks** were only run on one Windows machine. CPU utilisation and
  allocation counts, which section 8.2 of the PRD mentions, were not measured.
- **The release workflow** is part of phase 8.

## Prototype

The branch `wip/scanner-snapshot` holds a scanner, snapshot and export
prototype with unit tests. It was written before the phase order was set and
uses older types. It is a source of ideas and test cases for phases 5 and 6 and
is not meant to be merged. Phase 4 replaced its scanner. Its snapshots lack
metadata and an integrity hash.

## Next: phase 5

1. Compare CBOR, MessagePack and a custom binary format, and record the choice.
2. Snapshots with metadata, an integrity hash and a versioned format.
3. Comparison of snapshots, including mappings that came and went.
4. Safe file handling: damaged files, temporary files and access rights.

# Roadmap and status

The phases come from section 12 of the [PRD](PRD.md). They are done in order,
and each one is finished before the next starts.

| Phase | Content | Status |
|---|---|---|
| 0 | Architecture research | Done, except that the platform notes are unconfirmed |
| 1 | Repository foundation | Done, except logging and a first CI run |
| 2 | Core domain | Done |
| 3 | Native backends | **Next**, starting with Windows |
| 4 | Scanner engine | Not started, prototype exists |
| 5 | Snapshot engine | Not started, prototype exists |
| 6 | CLI | Not started |
| 7 | TUI | Not started |
| 8 | Stabilization and v0.1.0 | Not started |

## Open points

- **Section 3.3 of the PRD is incomplete.** Its end is missing from the source.
  It has to be filled in before phase 4.
- **CI has never run**, because the repository has not been pushed.
- **Logging** is decided but not added, since nothing logs yet. See the
  [architecture document](architecture.md#logging).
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

## Next: phase 3

1. A fixture process with known memory contents, for integration tests.
2. The Windows backend, tested against the fixture.
3. The Linux backend, tested against the fixture.
4. The macOS backend. It needs access to a Mac or a CI runner to be tested.
5. Decisions on the BSDs and Android.

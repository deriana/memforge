# Roadmap and status

The phases come from section 11 of the [PRD](PRD.md), version 2.0. Phases of
[version 1](PRD-v1.md) had other numbers, which older decision records and
commits still use. [Requirement tracking](requirements.md) has the details.

| Phase | Content | Status |
|---|---|---|
| 0 | Research and architecture | Done |
| 1 | Repository foundation | Done, except a first CI run |
| 2 | Core and backends | Windows and Linux done, macOS untested |
| 3 | Scanner | Done |
| 4 | Memory editor | Done |
| 5 | Freeze engine | Done |
| 6 | Protection manager | Done, not possible on Linux |
| 7 | Pointer scanner | Done |
| 8 | Snapshots and monitor | Done |
| 9 | CLI and TUI | Done |
| 10 | Optimization and release | Done, except what needs a push |

## Next

The [test plan](test-plan.md) with a real program, and then the steps
[before a release](#before-a-release), which need the repository to be
pushed. Version 1.0 also requires macOS to be tested, so the first release is
0.1.0.

## Gaps in finished phases

- The pointer scanner searches writable memory or all of it, but no other choice of
  regions.
- A pointer path is followed once at the start. If the program moves the value
  later, freezing and watching stay at the old address.

## After the PRD

- **Access for AI agents** is done, see [AI agents](mcp.md). It was tested with a
  client of our own, but not with a real agent yet.
- **A window** is done, see [the window](gui.md). It was opened on Windows, but only
  compiled for Linux and macOS.

## Open points

- **The macOS backend has never run.** It compiles, but it needs a Mac or a CI
  runner before it can be called supported.
- **The release workflow has never run**, because there is no version tag yet.
- **BSD has no backend**, as decided in
  [ADR 0004](adr/0004-no-bsd-backend-yet.md). Android compiles but is untested.
- **Benchmarks** were only run on one Windows machine, see
  [performance](performance.md).
- **The terminal interface** was used in a real terminal on Linux only. On Windows
  it was opened once and listed the processes. Its tests pass there, but they draw to
  memory.

## Prototype

The branch `wip/scanner-snapshot` holds a scanner, snapshot and export
prototype with unit tests. It was written before the phase order was set and
uses older types. The finished crates replaced it, so it can be deleted.

## Before a release

1. Go through the required parts of the [test plan](test-plan.md).
2. Let CI pass, above all on macOS.
3. Update [platform support](platform-support.md) with the results.
4. Set the date in the [changelog](../CHANGELOG.md) and the supported version in
   the [security policy](../SECURITY.md).
5. Push a version tag. The release workflow creates a draft to check and
   publish.

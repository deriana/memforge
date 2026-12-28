# Roadmap and status

The phases come from section 11 of the [PRD](PRD.md), version 2.0. Phases of
[version 1](PRD-v1.md) had other numbers, which older decision records and
commits still use. [Requirement tracking](requirements.md) has the details.

| Phase | Content | Status |
|---|---|---|
| 0 | Research and architecture | Done |
| 1 | Repository foundation | Done, except a first CI run |
| 2 | Core and backends | Windows and Linux done, macOS untested |
| 3 | Scanner | Done, some options are missing |
| 4 | Memory editor | Done in the CLI, basic in the TUI |
| 5 | Freeze engine | Done |
| 6 | Protection manager | **Next**, inspection works |
| 7 | Pointer scanner | Not started |
| 8 | Snapshots and monitor | Snapshots done, monitor not started |
| 9 | CLI and TUI | Done for the finished features |
| 10 | Optimization and release | Not started for this version |

## Next: phase 6

1. A platform-independent model for a requested protection, checked before use.
2. Changes with `VirtualProtectEx` and `mach_vm_protect`. Linux has no call that
   changes another process, so it reports that this is unsupported.
3. A record of the original protection, and a way to restore it.
4. Commands in the CLI and a screen in the TUI, both with a confirmation.

## Gaps in finished phases

- Scanner: pointer-sized integers, increased by and decreased by, a tolerance
  for floats, saving and loading results.
- Regions: allocation protection and filters for an exact protection.
- TUI: an editor screen that works without a scan.

## After the PRD

- **Access for AI agents**, for example as an MCP server, so that an agent can
  scan, read and change values without a person confirming each step. It should
  be off until the user turns it on, and limited to processes that the user
  chose.

## Open points

- **The macOS backend has never run.** It compiles, but it needs a Mac or a CI
  runner before it can be called supported.
- **CI and the release workflow have never run**, because the repository has not
  been pushed.
- **BSD has no backend**, as decided in
  [ADR 0004](adr/0004-no-bsd-backend-yet.md). Android compiles but is untested.
- **Benchmarks** were only run on one Windows machine, see
  [performance](performance.md). The time a write takes was not measured.
- **The terminal interface** was tried in a real terminal on Linux only. On
  Windows its tests pass, but they draw to memory.

## Prototype

The branch `wip/scanner-snapshot` holds a scanner, snapshot and export
prototype with unit tests. It was written before the phase order was set and
uses older types. The finished crates replaced it, so it can be deleted.

## Before a release

1. Push the repository and let CI pass, above all on macOS.
2. Update [platform support](platform-support.md) with the results.
3. Set the date in the [changelog](../CHANGELOG.md) and the supported version in
   the [security policy](../SECURITY.md).
4. Push a version tag. The release workflow creates a draft to check and
   publish.

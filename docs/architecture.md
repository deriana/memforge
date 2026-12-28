# Architecture

## Crates

A crate is created in the phase that first needs it, as decided in
[ADR 0001](adr/0001-grow-the-workspace-by-need.md).

The phases are those of [version 1 of the PRD](PRD-v1.md).

| Crate | Responsibility | Phase |
|---|---|---|
| `memforge-core` | Domain model and backend contract | 2, done |
| `memforge-platform` | Selects the backend for the current OS | 3, done |
| `memforge-platform-*` | One backend per OS; the only place for FFI | 3, macOS untested |
| `memforge-scanner` | Typed and pattern scans | 4, done |
| `memforge-snapshot` | Snapshot format and comparison | 5, done |
| `memforge-memory` | Checked changes to memory | Phase 4 of version 2, done |
| `memforge-freeze` | Keeps values from changing | Phase 5 of version 2, done |
| `memforge-protection` | Changes protections and restores them | Phase 6 of version 2, done |
| `memforge-pointer` | Finds and follows pointer paths | Phase 7 of version 2, done |
| `memforge-monitor` | Follows values as they change | Phase 8 of version 2, done |
| `memforge-app` | Services that the CLI and the TUI share | 6, done |
| `memforge-cli` | Command-line interface, the `memforge` program | 6, done |
| `memforge-tui` | Terminal interface, started by `memforge tui` | 7, done |
| `memforge-mcp` | Server for AI agents, started by `memforge mcp` | After version 2, done |
| `memforge-gui` | Window, a program of its own | After version 2, done |

## Dependencies

Arrows point from a crate to what it depends on.

```text
        cli        tui
          \        /
         memforge-app
       /     |      \  \
      /      |       \  freeze
     /       |        \  /
 scanner  snapshot  memory  protection  pointer  platform
       \     |      /        /           /        /    \
        \    |     /        /           /   platform-windows, -linux, -macos
         \   |    /        /           /         /
            core  <-----------------------------
```

`memforge-monitor`, which the CLI and the TUI use, depends only on core.
`memforge-mcp` stands next to the TUI. The CLI starts both.
`memforge-gui` uses the same services, but nothing depends on it, see
[ADR 0015](adr/0015-a-window-for-one-task.md).

- Core depends on no other MemForge crate and on no OS API.
- Scanner, snapshot, memory, protection, pointer and monitor reach a process only
  through the traits in core. They never see a concrete backend, so they can be tested
  with an in-memory one. `SnapshotMemory` is such a stand-in, too: it makes a
  snapshot readable like a process.
- Backends depend on core and nothing above it.
- The CLI and the TUI share `memforge-app`, and use the crates below it directly.
  [ADR 0007](adr/0007-application-services.md) explains the split.

## Backend contract

A backend implements up to four traits from core:

- `Platform` lists processes, reports capabilities and attaches to a process.
- `ProcessMemory` is an attached process. It lists regions and reads memory,
  and detaches when it is dropped.
- `WritableMemory` adds writing and has to be requested separately. Only
  `memforge-memory` uses it, see [ADR 0009](adr/0009-writing-memory.md).
- `ProtectableMemory` changes the protection and is separate as well. Only
  `memforge-protection` uses it, see [ADR 0011](adr/0011-changing-protection.md).

[ADR 0002](adr/0002-handle-based-backend.md) explains the split.

Each backend makes sure that it keeps talking to the same process, even if the
pid is reused. Windows holds a process handle and macOS a task port. Linux keeps
the `stat` file of the process open, which stops working when the process exits,
and checks it after every read.

Code that several backends need, such as reading page by page, is in
`memforge_core::backend`. It contains no OS calls. What scanner and snapshot
share, namely cancellation, progress and reading around holes, is in core too.

## Scanner

- `ScanSession` holds the state of a typed search. The first scan covers a list
  of regions, and each further scan only looks at the remaining candidates.
- `find_patterns` searches for any number of byte patterns in one pass.
- Memory is read in chunks that overlap by one byte less than the size of a
  value, so that a value across two chunks is found exactly once. Neighbouring
  regions are joined for the same reason.
- Chunks are processed in parallel, one batch at a time. That bounds the memory
  in use and gives regular points to report progress and to cancel. Results
  come in address order and do not depend on the number of threads.
- The remaining candidates can be saved and loaded, see
  [ADR 0013](adr/0013-saved-scan-results.md).
- Memory that cannot be read is skipped and counted. If the process exits, the
  scan fails and the session keeps its earlier results.

[ADR 0005](adr/0005-scanner-algorithms.md) holds the measurements behind the
search algorithm, the chunk size and the way candidates are stored.

## Freezing

A `Freezer` keeps any number of values with one thread. It writes through
`memforge-memory` and never on its own. The [freeze engine](freeze-engine.md)
describes the schedule, the limits and how it ends.

## Agents

`memforge-mcp` answers one request after the other. A second thread reads the
requests, so that a running search can be cancelled. Every call checks again
whether the process is an allowed one.
[ADR 0014](adr/0014-access-for-agents.md) has the reasons.

## Monitoring

A `Monitor` looks at up to 1000 values with one thread and only reads. It holds its
lock while it notes what it saw, but not while it reads, so a slow process never
blocks an interface that asks for the values. Values are compared as bytes, and
the latest 100 changes of each are kept. The thread is separate from the one that
freezes values, because looking must not delay writing.

## Snapshots

- `capture` writes regions to a file, `SnapshotReader` reads one and `compare`
  finds the differences between two. All of them work piece by piece, so memory
  use does not depend on the size of the snapshot.
- Added, removed and altered mappings are told apart by their start address.
  They refer to the captured regions, so two snapshots should be taken with the
  same selection.
- Files are written under a temporary name and renamed once they are complete.

The [format](snapshot-format.md) is versioned.
[ADR 0006](adr/0006-snapshot-format.md) explains the choice.

## Errors

Backends translate OS errors into `memforge_core::Error`. Cases a user can act
on, such as missing permission, an exited process or an unsupported operation,
have their own variant. Everything else becomes `Error::Os`, which keeps the
original error.

## Logging

Libraries emit events through `tracing`. The CLI prints them to the standard
error, by default only warnings. Memory contents are never logged.

## Tests

- Unit tests sit next to the code. The parsers for `/proc` are plain functions
  and are tested on every OS.
- `tests/integration` starts a fixture process with known memory contents and
  runs the native backend, the scanner, snapshots and the `memforge` program
  against it. Except for the benchmark,
  which attaches to itself, no other process is attached to.
- The scanner is also compared with testing every address one by one, on random
  memory layouts.

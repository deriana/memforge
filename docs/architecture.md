# Architecture

## Crates

A crate is created in the phase that first needs it, as decided in
[ADR 0001](adr/0001-grow-the-workspace-by-need.md).

| Crate | Responsibility | Phase |
|---|---|---|
| `memforge-core` | Domain model and backend contract | 2, done |
| `memforge-platform` | Selects the backend for the current OS | 3, done |
| `memforge-platform-*` | One backend per OS; the only place for FFI | 3, macOS untested |
| `memforge-scanner` | Typed and pattern scans | 4 |
| `memforge-snapshot` | Snapshot format and comparison | 5 |
| `memforge-cli` | Command-line interface | 6 |
| `memforge-tui` | Terminal interface | 7 |

## Dependencies

Arrows point from a crate to what it depends on.

```text
        cli        tui
          \        /
     application services
       /     |      \
 scanner  snapshot  platform
       \     |      /    \
        \    |     /   platform-windows, -linux, -macos, ...
         \   |    /      /
            core  <-----
```

- Core depends on no other MemForge crate and on no OS API.
- Scanner and snapshot reach a process only through the traits in core. They
  never see a concrete backend, so they can be tested with an in-memory one.
- Backends depend on core and nothing above it.
- The CLI and the TUI share the same application services. Where those live is
  decided in phase 6, when there are two callers to compare.

## Backend contract

A backend implements two traits from core:

- `Platform` lists processes, reports capabilities and attaches to a process.
- `ProcessMemory` is an attached process. It lists regions and reads memory,
  and detaches when it is dropped.

[ADR 0002](adr/0002-handle-based-backend.md) explains the split.

Each backend makes sure that it keeps talking to the same process, even if the
pid is reused. Windows holds a process handle and macOS a task port. Linux keeps
the `stat` file of the process open, which stops working when the process exits,
and checks it after every read.

Code that several backends need, such as reading page by page, is in
`memforge_core::backend`. It contains no OS calls.

## Errors

Backends translate OS errors into `memforge_core::Error`. Cases a user can act
on, such as missing permission, an exited process or an unsupported operation,
have their own variant. Everything else becomes `Error::Os`, which keeps the
original error.

## Logging

Libraries emit events through `tracing`. Only the binaries will install a
subscriber, so nothing is shown until phase 6. Memory contents are never logged.

## Tests

- Unit tests sit next to the code. The parsers for `/proc` are plain functions
  and are tested on every OS.
- `tests/integration` starts a fixture process with known memory contents and
  runs the native backend against it. No other process is attached to.

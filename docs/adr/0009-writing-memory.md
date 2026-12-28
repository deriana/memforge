# 0009: Writing memory needs its own access and never changes protection

Status: accepted, 2026-12-28

## Context

[Version 1 of the PRD](../PRD-v1.md) kept MemForge read-only. Version 2 asks for
an editor. A wrong change can crash a process or damage its data, and it cannot
be taken back once the process has acted on it.

`WriteProcessMemory` on Windows has a side effect: it makes read-only pages
writable for the duration of the call. The PRD forbids changing the protection
silently.

## Decision

- `Platform::attach_writable` returns a `WritableMemory`. `attach` still returns
  a `ProcessMemory`, which has no way to write and on Windows does not hold the
  right to. Scanning, watching and snapshots keep using that.
- `memforge-memory` is the only caller of `WritableMemory::write`. Before a write
  it checks that the whole range is mapped and writable, and refuses otherwise,
  so that a refusal never leaves half a change behind. Afterwards it reads the
  result back.
- The Windows backend also checks the protection itself and offers
  `WriteProcessMemory` only memory that is already writable.
- Shared memory is refused unless the user allows it, because other processes or
  a file can see the change.
- The process that is opened for writing must provably be the one that was
  scanned. If the start time is unknown, the write is refused.
- `Value` and `MemoryDataType` moved from the scanner to core, because writing
  must not depend on scanning.
- Both interfaces ask before every change. In a script, `--yes` replaces the
  question and `--expect` guards against an address that is out of date.

## Consequences

- The process keeps running, so its layout can change between the check and the
  write. The write can then stop halfway, which is reported.
- On Linux there is also a tiny gap between checking the pid and writing,
  because `process_vm_writev` takes a pid and not a handle.
- Program code and constants cannot be changed. Doing so needs the protection
  management of a later phase, as an explicit step.

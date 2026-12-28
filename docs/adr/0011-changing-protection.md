# 0011: Protection changes are planned, limited and temporary

Status: accepted, 2026-12-28

## Context

The [PRD](../PRD.md) asks for supported changes of memory protection that are
validated, reported and restored. It also forbids using them for code injection
or silently. A wrong protection crashes the process as soon as it touches the
memory.

## Decision

- `Platform::attach_protectable` returns a `ProtectableMemory`. It is separate
  from writing, so neither gets the rights of the other. Writing to memory never
  changes a protection, as [ADR 0009](0009-writing-memory.md) decided.
- `memforge-protection` makes a plan first. It names the whole pages that are
  affected and their current protection, which is what the user confirms. If the
  memory differs when the plan is carried out, nothing happens.
- MemForge never makes memory executable, and never makes program code writable.
  Changing the same memory again requires restoring it first, so the rule cannot
  be avoided in two steps. Guard pages are refused too.
- A change is made completely or not at all. If a part fails, the others are
  restored.
- Changes are temporary by default. They end with Ctrl+C in the command line, and
  with detaching or quitting in the terminal interface. `--keep` leaves them.
- Memory that the process has released or protected differently in the meantime
  is not restored, but left alone and reported.
- The Windows backend keeps copy-on-write and caching attributes, which the
  permissions `rwx` do not express.

## Consequences

- Programs that create code at run time cannot be changed in that respect.
- On Linux the operation is reported as unsupported, because `mprotect` only
  works on the calling process. Running code in the target would get around that,
  but that is code injection.
- If MemForge is killed or its window is closed, nothing is restored.
- With `--keep`, a removed right to execute cannot be given back.

# 0010: One thread freezes all values

Status: accepted, 2026-12-28

## Context

The [PRD](../PRD.md) asks for frozen values with an interval each, without a
thread per value, without overlapping writes and with a clean shutdown. The
terminal interface must not wait for any of it.

## Decision

- `memforge-freeze` runs one thread with a list of entries. It always takes the
  entry that is due first. With at most 1000 entries, searching the list is
  simpler than a priority queue and fast enough.
- The list is locked only to pick an entry and to record the result, never while
  the process is accessed. Interfaces can therefore look at it at any time.
- A change by the user gives the entry a new revision. A result for an older
  revision is dropped, so that it cannot hide the change.
- The value is read first and written only if it differs. That avoids needless
  writes and shows the current value as well.
- Entries of a process share one handle with the right to write. It is opened
  with the first entry and closed with the last one.
- A failed entry stays and is tried again, because memory can become writable
  again. An entry whose process has exited is never revived, since the pid could
  belong to another process.
- Freezing ends when the terminal interface detaches. Otherwise MemForge would
  keep changing a process that it no longer shows as attached.

## Consequences

- One process that responds slowly delays the entries of the others.
- There is no process in the background: frozen values are released when
  MemForge is closed.

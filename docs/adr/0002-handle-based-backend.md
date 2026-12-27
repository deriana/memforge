# 0002: Handle-based backend contract

Status: accepted, 2026-12-28

## Context

The PRD sketches a single `MemoryBackend` trait whose methods each take a pid
and offers it as a starting point. Taken literally it has three problems:

- Windows and macOS need a process handle or task port. It would have to be
  opened again for every read, or kept in a hidden cache inside the backend.
- Between two calls the process may exit and its pid may go to another process.
  A scan could then continue in the wrong one without noticing.
- Allocating a result for every read is wasteful for a scanner that reads in a
  loop.

## Decision

The contract is split in two. `Platform` lists processes and attaches to one.
Attaching returns a `ProcessMemory`, which owns the OS resources and offers
region listing and reading. Dropping it detaches.

`read` fills a buffer from the caller and returns the number of valid leading
bytes. A partial read is a normal result. An error means that nothing could be
read.

Both traits are object-safe and require `Send + Sync`, so that a scan can read
from several threads.

## Consequences

- On Windows and macOS an open handle keeps referring to the original process.
- Linux has no such handle in `process_vm_readv`. The Linux backend has to
  compare the process start time to detect a reused pid.
- Buffers can be reused between reads.
- Permission problems show up when attaching, before a scan starts. Individual
  reads can still fail.

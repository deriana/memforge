# 0003: Addresses as checked integers

Status: accepted, 2026-12-28

## Context

Addresses come from another process, which may have a different pointer width
and may be hostile. `usize` has the width of MemForge itself, and pointer types
invite dereferencing memory that is not ours. Unchecked arithmetic on untrusted
addresses would wrap around silently in release builds.

## Decision

`MemoryAddress` wraps a `u64` for every target. It implements no arithmetic
operators. Its methods return an `Option` if the result might not exist.

`AddressRange` checks its bounds once, when it is created. Pointer width is
modelled separately as `PointerWidth`, and an address or range can be tested
against it.

An alternative was a separate address type for each width. It would make every
component generic over the width, for a check that is only needed when an
address enters the program.

## Consequences

- An address cannot be mixed up with a size or a pid.
- Backends must check addresses against the target's width where the OS API
  could return one that does not fit.
- Targets with addresses wider than 64 bits are not supported.

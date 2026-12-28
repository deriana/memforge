# Memory model

How MemForge describes the memory of another process.

## Addresses

A `MemoryAddress` is a 64-bit number, not a pointer. It refers to memory in a
different process and must never be dereferenced. The target may use 32-bit
pointers even when MemForge is a 64-bit program, so the width is a property of
the process (`ProcessArchitecture::pointer_width`) and not of the host.

An `AddressRange` is half-open and never empty. It cannot be built if its end
would overflow, which means that code receiving one does not have to check
again. The one consequence is that the very last byte of the 64-bit address
space cannot be part of a range. User-space memory never reaches it.

[ADR 0003](adr/0003-addresses-as-checked-integers.md) records the reasoning.

## Regions

A `MemoryRegion` is a range with the same attributes throughout.

| Attribute | Meaning |
|---|---|
| State | `committed`, or `reserved` address space without storage |
| Type | `anonymous`, `mapped`, `image` or `unknown` |
| Permissions | Read, write and execute |
| Initial permissions | What the memory was allocated with. Only Windows says |
| Copy-on-write | Whether the first write to a page makes a private copy. Only Windows says |
| Shared | Whether other processes see writes, if the OS says |
| Guarded | Touching it raises a fault in the target |
| Backing | The file or module behind it |
| Label | A name from the OS for a mapping without a file, such as `[heap]` |

Unmapped address space is not reported as a region.

Attributes that an OS does not provide stay unknown instead of being guessed.
A filter for private mappings therefore skips regions whose sharing is unknown.

## A moving target

The process keeps running while it is inspected:

- A region may be gone or changed by the time it is read.
- A read may succeed for only the first part of a range. `ProcessMemory::read`
  returns how many bytes are valid.
- Two reads show two different moments. MemForge does not suspend the target,
  so a large scan is never a consistent picture.

## Identity

Operating systems reuse pids. A `ProcessIdentity` therefore includes the start
time, and comparing two of them gives one of three answers: the same process, a
different one, or unverifiable if a start time is missing. Callers have to
decide what to do in the third case.

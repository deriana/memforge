# Requirement tracking

Compares the code with the [PRD](PRD.md), version 2.0. Statuses:

- **Verified**: has code, and tests passed on Windows x86_64 and Linux x86_64.
- **Implemented**: has code, but was not tested as far as the note says.
- **In progress**: a part is missing.
- **Pending**: there is no code yet.

The same tests pass in CI on ARM64 and on macOS, there as root. See
[platform support](platform-support.md).

## Process management (3.1)

| Requirement | Status |
|---|---|
| List, filter and describe processes | Verified |
| Attach, detach, notice an exit, handle pid reuse | Verified |
| Show capabilities and access | Verified |

## Memory regions (3.2)

| Requirement | Status |
|---|---|
| Address, size, protection, state, type, sharing, backing file | Verified |
| Allocation protection and copy-on-write | Verified on Windows, other systems do not say |
| Filters for readable, writable, executable, private and module regions | Verified |
| Filters for an exact protection, such as read-only | Verified, in the TUI for the one of a selected region |

## Scanner (3.3, 3.4)

| Requirement | Status |
|---|---|
| Integers, floats and byte arrays | Verified |
| Pointer-sized integers | Verified, as the type `ptr` in the CLI. In the TUI, `u32` or `u64` |
| Equal, greater, less, between, unknown, increased, decreased, changed, unchanged | Verified |
| Increased by, decreased by | Verified |
| First scan, next scan, clear | Verified |
| Save and load results | Verified |
| Tolerance for floats | Verified |
| Alignment, chunks, parallel, progress, cancellation, bounded memory | Verified |
| Byte patterns with wildcards, several at once, across chunks | Verified |

## Memory writing (3.5)

| Requirement | Status |
|---|---|
| Typed values and raw bytes | Verified |
| Pointer-sized values | Verified, also with a 32-bit process on Windows |
| Check process identity, range and protection | Verified |
| Never change the protection silently | Verified |
| Report failed and partial writes, read the result back | Verified |
| Editor in the CLI | Verified |
| Editor in the TUI, with typed and hexadecimal views | Verified, part of the memory screen |

## Value freezing (3.6)

| Requirement | Status |
|---|---|
| Add, remove, turn on and off, one or all | Verified |
| Choose the value and the interval | Verified |
| Show the current value and the status | Verified |
| Notice failed writes, invalid addresses and an exit | Verified |
| One scheduler, bounded, no overlapping writes, clean end | Verified |
| Freeze manager in the TUI | Verified |
| Several values at once in the CLI | Verified |

## Protection management (3.7)

| Requirement | Status |
|---|---|
| Show read, write, execute, no access, guard pages and copy-on-write | Verified |
| Check a request, refuse unsupported changes | Verified |
| Change with `VirtualProtectEx` | Verified |
| Change with `mach_vm_protect` | Implemented, not run |
| Linux | Reported as unsupported, there is no such call |
| Report the previous protection and restore it | Verified |
| Restore on Ctrl+C in the CLI | Implemented, only the restoring itself is tested |
| Never silently, separate from writing, no code injection | Verified |
| Protection manager in the TUI | Verified, part of the memory screen |

## Pointer scanner (3.8)

| Requirement | Status |
|---|---|
| Find pointers of 32 and 64 bits, check that they point to mapped memory | Verified |
| Paths of several pointers with positive and negative offsets | Verified |
| Bases relative to a module, or a fixed address | Verified |
| Follow and check paths again, also after a restart | Verified |
| Compare paths across snapshots | Verified |
| Limits for depth, offsets, pointers and paths, filter for modules | Verified |
| Parallel, progress, cancellation | Verified |
| Filter for the searched memory | In progress: writable or all of it |
| Pointer scanner in the TUI | Verified, with a choice of limits |
| Paths in place of an address for reading, writing, freezing, watching and protecting | Verified for reading and writing, implemented for the others |

## Snapshots (3.9)

| Requirement | Status |
|---|---|
| Create, save, load, compare, export, verify | Verified |
| Compare memory mappings | Verified |
| Pointer candidates | Verified, found in the snapshot instead of stored in it |

## Real-time monitor (3.10)

| Requirement | Status |
|---|---|
| Watch selected addresses, add and remove them | Verified |
| Show the current and the previous value, notice changes | Verified, unless a change is undone between two looks |
| Show when the value was read and when it changed | Verified |
| Choose the interval | Verified |
| Groups | Verified in the TUI, the CLI has names only |
| Never block the interface | Verified |

## AI agents (not in the PRD)

| Requirement | Status |
|---|---|
| Find, read, change and freeze values through MCP | Verified with a test client, not with a real agent |
| Off by default, limited to chosen processes, read-only unless allowed | Verified |

## Window (not in the PRD)

| Requirement | Status |
|---|---|
| Find, change and freeze a number with the mouse | Verified by tests that click on what is drawn |
| Remember a value by its pointer paths | Verified by tests. With a real game, a typed-in path showed the right value, but a restart was not tried in the window |
| Opens on Windows | Verified by hand, also with a real game |
| Opens on Linux and macOS | Only compiled |

## Release (8 to 14)

| Requirement | Status |
|---|---|
| Benchmarks for scanning, writing, freezing, pointers and snapshots | Done on one Windows machine, see [performance](performance.md) |
| Security and stability | Done, see the [security audit](security-audit.md) |
| Required documents | Done |
| Tests on macOS and ARM64 | Verified in CI |
| Release archives, installer and AppImage | Built and tried by the release workflow |

## Platforms (2, 5)

| Requirement | Status |
|---|---|
| Windows x86_64 | Verified |
| Linux x86_64 | Verified |
| Windows ARM64, Linux ARM64 | Verified in CI |
| macOS | Verified in CI, as root |
| BSD | Pending, see [ADR 0004](adr/0004-no-bsd-backend-yet.md) |
| CI on all platforms | Verified, except for BSD and Android, which are only compiled |

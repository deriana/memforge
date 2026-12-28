# Security audit

A review of the code on 2026-12-28, before the first release. It was done as part
of the development and not by an independent party. The
[security model](security-model.md) says what MemForge promises.

## Scope

- Every use of `unsafe`.
- Everything that reads data from another process or from a file.
- The dependencies and the workflows.
- The 15 requirements in section 8 of the [PRD](PRD.md).

## Unsafe code

`unsafe` appears only in the three backends, in the program that the tests attach
to, and in one benchmark that counts allocations. All other crates forbid it. Each
block has a comment that explains why it is sound, which the linter enforces.

- Addresses of the other process are only passed to the operating system, which
  checks them. MemForge never dereferences one.
- Each buffer is passed with its own length, and the number of bytes that the
  system reports is checked before it is used.
- Handles and ports are released exactly once, by the value that owns them.

No unsound block was found. The code for macOS was only read, because it had
not run by then. Its tests have passed since.

## Findings

| Finding | Result |
|---|---|
| A next scan read candidates that lie close together with a single call. A process could arrange its memory so that a single buffer grew to 64 MiB, and several are in use at once | Fixed: at most 256 KiB for each call |
| The Arabic letter mark and the line and paragraph separators were not replaced in text for the terminal | Fixed |
| The regions in a snapshot file can take up several times the 64 MiB that the file may use for them | Accepted: there is a limit, and the user chose the file |
| Between the check of a protection and the write, the process can change it | Accepted, see [ADR 0009](adr/0009-writing-memory.md). MemForge asks for one write to one address, never for a new protection |
| Linux has no call to write to a process that rules out a reused pid | Accepted: MemForge checks right before the write |
| On Windows, files get the access rights of their folder | Accepted and documented |

`memforge mcp` was added after this review. Its tests cover processes that are not
allowed, reused pids, changes without `--write`, wrong arguments and messages that
are too long.

## Dependencies

- All 168 packages in `Cargo.lock` were looked up in the [OSV](https://osv.dev)
  database, which includes the advisories of RustSec. None had a known
  vulnerability on that day.
- `audit.yml` repeats this for every change of `Cargo.lock` and once a week. On
  the same day it reported RUSTSEC-2026-0724 in `zbus`, which only the window for Linux
  uses. Version 5.19.1 fixes it, but the advisory did not list that version yet.
- All licenses permit use in a program under the MIT license. The release archives
  contain their texts.

## Workflows

They only have the right to read the repository, except for the step that creates
the draft of a release. They use three actions, all from GitHub, by their major
version and not by a fixed commit.

## Requirements of the PRD

| Requirement | How it is met |
|---|---|
| No unauthorized manipulation, bypassed boundary or raised privilege | MemForge uses documented calls with the rights of the user, and reports a refusal |
| No stealth, hidden attachment or code injection | There is no code for it. Memory never becomes executable |
| Explicit changes | Each one is confirmed, or allowed with `--yes` |
| Validated addresses, partial reads and writes | Checked ranges, tests with memory that disappears |
| Termination of the process | Reported as its own error, tests that end the process in between |
| Bounded pointer searches | Limits for depth, offsets, pointers, links and paths |
| Documented unsafe blocks | See above |
| Protected snapshots | Created for the current user only on Unix, confirmed, with a warning about their contents |
| Clean end of the scheduler | Dropping it waits for the thread, which has tests |
| Restored protection | Restored when detaching, quitting or pressing Ctrl+C. The last one was not tried in a real terminal |

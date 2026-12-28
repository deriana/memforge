# Changelog

This file follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
the project uses [Semantic Versioning](https://semver.org).

## [Unreleased]

## [0.1.0] - 2026-12-28

The first release.

### Added

- `memforge-core` with the domain model: checked addresses and ranges, process
  identity that survives pid reuse, memory regions and filters, platform
  capabilities, shared errors and the backend contract.
- Backends for Windows and Linux: process listing, memory regions and reading.
- A backend for macOS, which was only tested as root.
- Explicit errors on systems without a backend.
- `memforge-scanner`: scans for typed values that are narrowed down step by
  step, and search for byte patterns with wildcards. Scans run in parallel,
  report progress and can be cancelled.
- `memforge-snapshot`: snapshot files with metadata, compression and an integrity
  hash, and a comparison that reports changed bytes and mappings.
- The `memforge` program with commands for processes, memory, scans and
  snapshots, JSON output, exit codes and cancellation with Ctrl+C.
- A terminal interface, `memforge tui`, with the same functions and keyboard
  control.
- `memforge-memory`: typed values and bytes in the memory of a process can be
  changed, with `memforge memory write` or from the scan results of the terminal
  interface. Read-only and shared memory is protected.
- `memforge-freeze`: values can be kept from changing, with
  `memforge memory freeze` or on the freeze screen of the terminal interface.
- `memforge-protection`: the protection of memory can be changed for a while, with
  `memforge memory protect` or on the memory screen of the terminal interface.
  Not available on Linux.
- `memforge-pointer`: paths of pointers from a module to a value can be found,
  saved and followed after a restart or in a snapshot, with `memforge pointer` or
  on the pointer screen of the terminal interface.
- `memforge-monitor`: values can be watched as they change, with
  `memforge memory watch` or on the monitor screen of the terminal interface.
- A memory editor in the terminal interface, with bytes, typed values and the
  current state of the selected one.
- Pointer paths can take the place of an address in the `memory` commands, the
  editor and the monitor.
- `memforge memory freeze --also` keeps several values at once.
- Scans accept a tolerance such as `100 +- 0.5` and changes by a known amount such
  as `increased by 5`. The type `ptr` is an integer as large as a pointer.
- The results of a scan can be saved, and a later scan can go on with them, with
  `--output` and `--load` or on the scanner screen.
- The number of pointers that a search remembers can be raised in the terminal
  interface.
- Regions show their initial protection and copy-on-write on Windows, and can be
  filtered by an exact protection.
- `memforge mcp` lets AI agents find and change values in processes that the user
  chose, through the Model Context Protocol.
- `memforge-gui`, a window that leads from choosing a program to changing a number in
  it. A box next to each match freezes it.
- The window can remember a value by its pointer paths, and finds it again when the
  program is opened the next time.
- An installer for Windows, which also makes `memforge` available in every terminal.
- An AppImage with the window for Linux on x86_64.
- Monitoring of a process for exits, restarts and changes of its memory layout.

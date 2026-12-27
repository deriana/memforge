# MEMFORGE

## Product Requirements Document (PRD) & Engineering Specification

> **Note:** the source text of this document ends partway through section 3.3.
> Everything after that point still has to be added.

**Project Name:** MemForge\
**Tagline:** Cross-Platform Process Memory Scanner & Inspector\
**Category:** Systems Programming / Operating Systems / Memory Inspection\
**Primary Language:** Rust\
**Project Type:** Open-Source Developer Tool\
**Interface:** CLI + TUI\
**License:** MIT\
**Development Approach:** Modular, Test-Driven, Platform-Agnostic Core

---

# 1. PROJECT VISION

Build MemForge, a lightweight, high-performance, cross-platform process memory inspection tool written entirely in Rust.

MemForge is inspired by the underlying technical concepts of tools such as Cheat Engine, but focuses on systems engineering, operating system internals, virtual memory inspection, binary data analysis, and application debugging.

The application should provide developers with an interface to:

- Enumerate running processes.
- Inspect process memory regions.
- Understand virtual address space layouts.
- Search byte patterns and primitive data types.
- Perform multi-stage memory searches.
- Compare memory snapshots.
- Inspect memory permissions.
- Analyze changes in memory over time.
- Export memory inspection results.

The system must be designed for legitimate debugging, educational experimentation, and authorized process inspection.

**Core engineering objective:** Build a genuinely portable memory inspection engine without coupling the scanning engine to any particular operating system.

# 2. PLATFORM REQUIREMENTS

Cross-platform support is a fundamental requirement, not a future enhancement.

The architecture must support the following operating systems:

## Tier 1 — Primary Platforms

- Windows 10 and Windows 11 (x86_64, ARM64 where supported).
- Linux (x86_64, ARM64).
- macOS (Intel x86_64 and Apple Silicon ARM64).

## Tier 2 — Extended Platforms

- FreeBSD (x86_64, ARM64 where supported).
- OpenBSD (where operating system APIs permit).
- NetBSD.
- Android (ARM64, with platform restrictions).
- Other Unix-like operating systems where compatible APIs exist.

Do not promise identical functionality across all operating systems.

Instead, implement a capability-based architecture.

Every platform must expose its supported capabilities through a common interface.

For example:

| Capability | Windows | Linux | macOS | BSD |
|---|---|---|---|---|
| Process enumeration | Native API | /proc | libproc | Native API |
| Memory mapping inspection | VirtualQueryEx | /proc/maps | Mach VM APIs | Native API |
| Memory reading | ReadProcessMemory | process_vm_readv | Mach APIs | Native API |
| Memory writing | Restricted | Restricted | Restricted | Restricted |
| Memory protection inspection | Native API | /proc/maps | Mach VM APIs | Native API |
| Snapshot comparison | Core | Core | Core | Core |
| Pattern scanning | Core | Core | Core | Core |

This table represents architectural targets, not guaranteed API availability. Validate each implementation against actual OS permissions and API limitations.

# 3. PRODUCT REQUIREMENTS DOCUMENT

## 3.1 Process Management

The application must provide:

- Process enumeration.
- PID and process name.
- Executable path when accessible.
- Architecture identification.
- Process owner information when accessible.
- Process filtering and searching.
- Process selection.
- Process attachment and detachment.
- Process access capability reporting.

Processes that cannot be inspected must display an explicit permission or capability error.

## 3.2 Memory Region Inspector

Provide a memory mapping inspector.

Each region should expose:

- Base address.
- Region size.
- End address.
- Memory state.
- Memory type.
- Read permission.
- Write permission.
- Execute permission.
- Shared/private status when available.
- Backing file or mapped module when available.

Support filtering by:

- Readable regions.
- Writable regions.
- Executable regions.
- Read-write regions.
- Private mappings.
- Module-associated mappings.

Do not assume that all memory mappings are readable or stable.

## 3.3 Memory Scanner

Implement a reusable scanning engine.

Supported data types:

- Int8 / UInt8.
- Int16 / UInt16.
- Int32 / UInt32.
- Int64 / UInt64.
- Float32.
- Float64.
- Raw byte arrays.

Supported comparison operations:

- Exact value.
- Greater than.
- Less than.
- Greater than or equal.
- Less than or equal.
- Unknown initial value.
- Increased value.
- Decreased value.
- Changed value.
- Unchanged value.
- Between two values.

Support first-stage and subsequent snapshot

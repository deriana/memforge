# MEMFORGE
## Product Requirements Document (PRD)
### Cross-Platform Process Memory Editor, Scanner & Inspector

**Project Name:** MemForge  
**Version:** 2.0  
**Project Type:** Open-Source Systems Programming Tool  
**Primary Language:** Rust  
**Interface:** CLI + TUI  
**License:** MIT  
**Target Platforms:** Windows, Linux, macOS, BSD  
**Architecture:** Modular, Cross-Platform, Platform-Agnostic Core

---

# 1. PROJECT OVERVIEW

## 1.1 Description

MemForge is a high-performance, cross-platform process memory inspection and manipulation toolkit written in Rust.

The project is inspired by the core technical capabilities of Cheat Engine, focusing on virtual memory inspection, value scanning, memory modification, pointer analysis, memory protection management, and real-time value monitoring.

MemForge aims to provide a modular developer-oriented environment for understanding and interacting with process memory.

The application should support:

- Process enumeration and attachment.
- Virtual memory region inspection.
- Multi-stage value scanning.
- Array of Bytes scanning.
- Memory reading and writing.
- Value freezing.
- Memory protection inspection and management.
- Pointer scanning and pointer path resolution.
- Memory snapshots and comparisons.
- Real-time memory monitoring.
- Cross-platform native operating system integration.

The application is intended for authorized debugging, reverse engineering, educational systems programming, and controlled experimentation with processes owned by the user or explicitly authorized for inspection.

## 1.2 Project Objectives

1. Build a functional memory manipulation engine using Rust.
2. Support multiple operating systems through native platform backends.
3. Separate scanning, writing, freezing, and pointer analysis into independent subsystems.
4. Provide an efficient and responsive CLI/TUI.
5. Maintain memory safety and process stability.
6. Provide accurate platform capability detection.
7. Minimize unnecessary dependencies and abstractions.

## 1.3 Product Philosophy

MemForge follows these principles:

- Performance without sacrificing correctness.
- Cross-platform architecture without pretending OS APIs are identical.
- Explicit permissions and capability reporting.
- Modular feature development.
- Readable and maintainable Rust code.
- No unnecessary abstraction.
- No hidden operations or silent privilege escalation.

---

# 2. PLATFORM SUPPORT

Cross-platform support is a primary architectural requirement.

## 2.1 Primary Platforms

| Operating System | Architecture |
|---|---|
| Windows 10/11 | x86_64, ARM64 |
| Linux | x86_64, ARM64 |
| macOS | x86_64, ARM64 |

## 2.2 Extended Platforms

- FreeBSD.
- OpenBSD.
- NetBSD.

Android may be considered as a separate future target because its application sandbox and process permissions differ significantly from desktop operating systems.

## 2.3 Platform Capability Matrix

Every backend must independently declare its capabilities.

| Capability | Windows | Linux | macOS | BSD |
|---|---|---|---|---|
| Process enumeration | Required | Required | Required | Target |
| Memory inspection | Required | Required | Required | Target |
| Memory reading | Required | Required | Required | Target |
| Memory writing | Required | Required | Restricted | Target |
| Value freezing | Required | Required | Restricted | Target |
| Protection inspection | Required | Required | Required | Target |
| Protection modification | Required | Required | Restricted | Target |
| Pointer scanning | Core-dependent | Core-dependent | Core-dependent | Core-dependent |

These are implementation targets, not guarantees of unrestricted access.

Unsupported operations must be reported accurately.

---

# 3. FUNCTIONAL REQUIREMENTS

## 3.1 Process Management

Implement process discovery and management.

Features:

- Enumerate running processes.
- Display PID.
- Display process name.
- Display executable path when accessible.
- Display process architecture.
- Display process owner when accessible.
- Filter and search processes.
- Attach to selected processes.
- Detach from processes.
- Detect process termination.
- Track process identity to handle PID reuse.

Process attachment must maintain a valid process handle or equivalent platform resource.

Display access permissions and supported capabilities before enabling operations.

## 3.2 Memory Region Inspector

Implement a virtual memory region browser.

Each memory region should expose:

- Base address.
- Region size.
- End address.
- Current protection.
- Original or allocation protection when available.
- Memory state.
- Memory type.
- Readable status.
- Writable status.
- Executable status.
- Private/shared classification.
- Backing module or file when available.

Filtering:

- Read-only.
- Read-write.
- Execute.
- Read-execute.
- Read-write-execute.
- Private memory.
- Mapped memory.
- Module-associated memory.

The inspector must handle changing mappings and inaccessible regions.

## 3.3 Memory Scanner

Implement a multi-stage memory scanning engine.

### Supported Data Types

- Int8 / UInt8.
- Int16 / UInt16.
- Int32 / UInt32.
- Int64 / UInt64.
- Float32.
- Float64.
- Pointer-sized integers.
- Array of Bytes.
- Custom byte sequences.

### Supported Scan Operations

- Exact Value.
- Greater Than.
- Less Than.
- Greater Than or Equal.
- Less Than or Equal.
- Between.
- Unknown Initial Value.
- Increased Value.
- Decreased Value.
- Increased By.
- Decreased By.
- Changed Value.
- Unchanged Value.

### Scan Workflow

Implement:

1. First Scan.
2. Next Scan.
3. Refine Results.
4. Clear Results.
5. Save Results.
6. Load Previous Results.

### Technical Requirements

- Endianness awareness.
- Architecture-aware pointer sizes.
- Alignment configuration.
- Floating-point tolerance.
- Chunk-based scanning.
- Boundary-safe scanning.
- Parallel execution.
- Cancellation support.
- Progress reporting.
- Bounded memory usage.

Scanning must use the selected process's actual readable memory regions.

## 3.4 Array of Bytes Scanner

Provide hexadecimal byte-pattern scanning.

Example:

```text
48 8B ?? ?? 89 45
```

Features:

- Exact bytes.
- Wildcards.
- Partial wildcards.
- Multiple patterns.
- Cross-chunk matching.
- Match address reporting.
- Match offset reporting.

Evaluate efficient algorithms such as Boyer-Moore-Horspool.

Avoid unnecessary allocations and benchmark alternative implementations.

## 3.5 Memory Writing Engine

Implement controlled memory modification capabilities.

Memory writing must be a dedicated subsystem separate from memory scanning.

### Features

- Write typed values.
- Write raw byte arrays.
- Write integer values.
- Write floating-point values.
- Write pointer-sized values.
- Write to selected addresses.
- Validate target memory ranges.
- Validate process identity.
- Report write failures.
- Verify written values when readable.

### Supported Data Types

- Int8 / UInt8.
- Int16 / UInt16.
- Int32 / UInt32.
- Int64 / UInt64.
- Float32.
- Float64.
- Pointer-sized values.
- Raw bytes.

### Requirements

- Check process access permissions.
- Validate address arithmetic.
- Detect inaccessible memory.
- Handle partial operations.
- Avoid writing outside explicitly selected ranges.
- Never silently modify memory protection.
- Provide clear operation results.

The initial implementation must support authorized modifications to developer-owned or explicitly authorized processes.

Do not implement code injection, security bypasses, stealth manipulation, or unauthorized privilege escalation.

## 3.6 Value Freezing Engine

Implement a value freezing subsystem.

Value freezing allows the application to periodically maintain a selected value in a controlled target process.

### Features

- Add freeze entry.
- Remove freeze entry.
- Enable/disable individual entries.
- Enable/disable all entries.
- Configure update interval.
- Configure target value.
- Monitor current value.
- Display freeze status.
- Detect failed write operations.
- Detect process termination.
- Detect invalid memory addresses.

### Freeze Entry Model

Conceptual structure:

```rust
struct FreezeEntry {
    id: FreezeId,
    process: ProcessIdentity,
    address: MemoryAddress,
    data_type: MemoryDataType,
    target_value: MemoryValue,
    interval: Duration,
    enabled: bool,
    status: FreezeStatus,
}
```

### Runtime Requirements

- Use a dedicated scheduler.
- Avoid creating one thread per freeze entry.
- Use bounded execution resources.
- Prevent overlapping writes to the same entry.
- Support cancellation.
- Handle process termination.
- Avoid blocking the TUI.
- Report write failures.

The freezing subsystem must have a clear lifecycle and shutdown procedure.

## 3.7 Memory Protection Management

Implement memory protection inspection and controlled protection modification.

### Protection Inspection

Display:

- Read.
- Write.
- Execute.
- No Access.
- Copy-on-Write where applicable.
- Guard status where applicable.

Represent native protection flags through a platform-independent protection model.

### Protection Management

Provide controlled operations for authorized target memory.

Requirements:

- Inspect current protection.
- Validate requested protection.
- Request supported protection changes through native APIs.
- Report original protection when available.
- Restore previous protection when appropriate.
- Detect unsupported transitions.
- Handle OS permission failures.
- Never silently alter protection.

Protection modification must be isolated from ordinary memory writing.

Do not use protection management to bypass security boundaries or enable code injection.

## 3.8 Pointer Scanning Engine

Implement pointer discovery and pointer path analysis.

Pointer scanning is a separate subsystem from ordinary value scanning.

### Core Features

- Pointer-sized value detection.
- Candidate pointer identification.
- Pointer chain analysis.
- Multi-level pointer paths.
- Offset representation.
- Pointer path resolution.
- Pointer path validation.
- Re-scan pointer candidates.
- Compare pointer paths across memory snapshots.

### Pointer Path Representation

Conceptual structure:

```rust
struct PointerPath {
    base_address: MemoryAddress,
    offsets: Vec<isize>,
    target_address: MemoryAddress,
    depth: usize,
}
```

### Requirements

- Support 32-bit and 64-bit target architectures.
- Handle signed and unsigned offsets correctly.
- Validate every address calculation.
- Detect overflow and invalid paths.
- Respect memory region boundaries.
- Avoid treating arbitrary integers as valid pointers without validation.
- Support candidate filtering.
- Support bounded search depth and result limits.

### Pointer Scanning Modes

- Static base address analysis.
- Module-relative base analysis.
- Multi-level pointer discovery.
- Pointer path revalidation.
- Snapshot-based pointer comparison.

### Performance

Pointer scanning can be expensive.

Implement:

- Bounded depth.
- Candidate filtering.
- Memory range filtering.
- Efficient indexing where justified.
- Parallel candidate processing.
- Cancellation.
- Progress reporting.

Do not perform unbounded recursive searches.

Pointer scanning must not attempt to bypass process protections.

## 3.9 Memory Snapshot System

Implement persistent memory snapshots.

Features:

- Create snapshot.
- Save snapshot.
- Load snapshot.
- Compare snapshots.
- Export results.
- Validate integrity.
- Compare memory mappings.
- Compare pointer candidates.

Snapshot metadata:

```text
Snapshot
├── format_version
├── timestamp
├── process_identity
├── process_architecture
├── operating_system
├── captured_regions
├── region_metadata
├── pointer_candidates
└── integrity_hash
```

Storage requirements:

- Versioned format.
- Optional compression.
- Bounded memory usage.
- Integrity validation.
- Corruption detection.
- Backward compatibility.

Snapshots may contain sensitive information. Allow users to control capture scope and exported data.

## 3.10 Real-Time Memory Monitor

Provide a monitoring subsystem.

Features:

- Monitor selected addresses.
- Display current values.
- Detect value changes.
- Display previous values.
- Show update timestamps.
- Configure refresh intervals.
- Add/remove watched addresses.
- Group watched values.

The monitor must not block the interface.

---

# 4. APPLICATION ARCHITECTURE

## 4.1 Architecture Overview

MemForge must use a modular workspace architecture.

```text
Presentation Layer
├── CLI
└── TUI
     |
     v
Application Layer
├── Process Service
├── Scanner Service
├── Memory Service
├── Freeze Service
├── Protection Service
├── Pointer Service
└── Snapshot Service
     |
     v
Domain / Core Layer
├── Process Models
├── Memory Models
├── Address Types
├── Scan Models
├── Pointer Models
└── Capability Models
     |
     v
Platform Abstraction Layer
├── Windows Backend
├── Linux Backend
├── macOS Backend
└── BSD Backend
```

## 4.2 Proposed Cargo Workspace

```text
memforge/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── README.md
├── LICENSE
├── SECURITY.md
├── CONTRIBUTING.md
│
├── docs/
│   ├── PRD.md
│   ├── architecture.md
│   ├── platform-support.md
│   ├── security-model.md
│   ├── memory-model.md
│   ├── roadmap.md
│   └── adr/
│
├── crates/
│   ├── memforge-core/
│   ├── memforge-platform/
│   ├── memforge-platform-windows/
│   ├── memforge-platform-linux/
│   ├── memforge-platform-macos/
│   ├── memforge-platform-bsd/
│   ├── memforge-scanner/
│   ├── memforge-memory/
│   ├── memforge-freeze/
│   ├── memforge-protection/
│   ├── memforge-pointer/
│   ├── memforge-snapshot/
│   ├── memforge-monitor/
│   ├── memforge-cli/
│   └── memforge-tui/
│
├── tests/
│   ├── fixtures/
│   ├── unit/
│   ├── integration/
│   └── cross-platform/
│
└── .github/
    └── workflows/
```

The structure may be adjusted when justified by actual dependencies and implementation complexity.

Do not create empty crates without a concrete responsibility.

## 4.3 Core Architecture Rules

- Core must remain platform-independent.
- Scanner must not call native OS APIs directly.
- Memory operations must go through platform abstractions.
- Freeze must use the memory service.
- Pointer scanning must reuse validated memory reading abstractions.
- Snapshot must remain independent from CLI/TUI.
- TUI and CLI must share application services.
- No circular dependencies.

---

# 5. PLATFORM BACKENDS

Each operating system must implement native memory operations independently.

## 5.1 Windows

Investigate and use appropriate native APIs:

- Process enumeration APIs.
- OpenProcess.
- VirtualQueryEx.
- ReadProcessMemory.
- WriteProcessMemory.
- VirtualProtectEx.
- QueryFullProcessImageName.

Implement appropriate handle management and access rights.

Ensure that protection changes are tracked and restored where appropriate.

## 5.2 Linux

Investigate:

- `/proc/<pid>/maps`.
- `/proc/<pid>/stat`.
- `/proc/<pid>/status`.
- `process_vm_readv`.
- `process_vm_writev`.
- `mprotect` for applicable process-local operations.
- Appropriate ptrace interfaces where required and authorized.

Do not assume Linux distributions expose identical security configurations.

Respect:

- ptrace access policy.
- Yama.
- SELinux.
- AppArmor.
- Process ownership restrictions.

## 5.3 macOS

Investigate:

- Mach task APIs.
- Mach VM inspection.
- Mach VM read interfaces.
- Mach VM write interfaces.
- Mach VM protection interfaces.
- libproc.

Account for:

- SIP.
- Hardened Runtime.
- Entitlements.
- Task port permissions.
- Apple Silicon architecture.

Some operations may remain unavailable for protected processes even when the application is running with elevated privileges.

Document these limitations accurately.

## 5.4 BSD

Research native APIs independently for:

- FreeBSD.
- OpenBSD.
- NetBSD.

Do not reuse Linux assumptions.

Implement each supported operation only after validating API availability and permissions.

---

# 6. TECHNICAL STACK

Primary:

- Rust stable.
- Cargo workspace.

Recommended dependencies:

| Purpose | Dependency |
|---|---|
| CLI | clap |
| TUI | ratatui |
| Terminal | crossterm |
| Parallel processing | rayon |
| Serialization | serde |
| Error handling | thiserror |
| Application errors | anyhow |
| Logging | tracing |
| Async runtime | tokio, if justified |
| Property testing | proptest |
| Benchmarking | criterion |
| Windows APIs | windows |
| Unix APIs | libc |
| Snapshot format | CBOR / MessagePack evaluation |

Every dependency must be evaluated for maintenance, compatibility, and licensing.

---

# 7. USER INTERFACE

## 7.1 Main Navigation

```text
MemForge
├── Process Manager
├── Memory Inspector
├── Memory Scanner
├── Memory Editor
├── Freeze Manager
├── Protection Manager
├── Pointer Scanner
├── Memory Monitor
├── Snapshot Manager
├── Platform Capabilities
└── Settings
```

## 7.2 Process Manager

Display process metadata and attachment status.

## 7.3 Memory Scanner

Display scan type, data type, comparison operator, value, progress, and results.

## 7.4 Memory Editor

Display selected address, current value, data type, and modification status.

Support typed and hexadecimal views.

## 7.5 Freeze Manager

Display:

- Entry ID.
- Address.
- Data type.
- Target value.
- Current value.
- Interval.
- Status.

## 7.6 Protection Manager

Display memory regions and their protection attributes.

Make current and requested protection states visually distinguishable.

## 7.7 Pointer Scanner

Display:

- Base address.
- Offset chain.
- Depth.
- Resolved target.
- Validation status.

## 7.8 Snapshot Manager

Display saved snapshots and comparison results.

## 7.9 UX Requirements

- Keyboard-driven.
- Non-blocking operations.
- Progress reporting.
- Cancellation.
- Consistent navigation.
- Clear error states.
- No silent failures.

---

# 8. SECURITY AND STABILITY

The application must operate within OS-enforced permissions.

Requirements:

1. No unauthorized process manipulation.
2. No security boundary bypass.
3. No stealth or evasion mechanisms.
4. No arbitrary code injection.
5. No automatic privilege escalation.
6. No hidden process attachment.
7. Explicit memory modification operations.
8. Validate every target address.
9. Handle process termination safely.
10. Handle partial reads and writes.
11. Avoid unbounded pointer searches.
12. Document unsafe Rust blocks.
13. Protect snapshot data.
14. Ensure clean scheduler shutdown.
15. Restore temporary protection changes where applicable.

Use developer-owned test processes for all integration testing.

---

# 9. PERFORMANCE REQUIREMENTS

Optimize only after correctness is established.

Measure:

- Memory scanning throughput.
- Write operation latency.
- Freeze scheduler overhead.
- Pointer candidate processing.
- Snapshot creation time.
- Snapshot comparison time.
- Peak memory usage.
- CPU utilization.

Implement:

- Chunk-based processing.
- Buffer reuse.
- Bounded concurrency.
- Efficient candidate filtering.
- Cancellation.
- Progress reporting.

Do not create a thread for every memory address or freeze entry.

---

# 10. TESTING STRATEGY

## 10.1 Dedicated Test Fixture

Create a separate executable for integration testing.

It should allocate known memory buffers and expose deterministic test values.

The fixture must support controlled value changes and process termination.

Use this fixture to test:

- Memory reading.
- Memory writing.
- Value freezing.
- Protection inspection.
- Supported protection transitions.
- Pointer path resolution.
- Snapshot creation.
- Snapshot comparison.

## 10.2 Unit Tests

Test:

- Address arithmetic.
- Pointer width.
- Endianness.
- Typed conversion.
- Scan comparisons.
- Pattern matching.
- Pointer chain resolution.
- Freeze scheduling.
- Snapshot serialization.
- Protection mapping.

## 10.3 Cross-Platform Tests

Run CI on:

- Windows x86_64.
- Linux x86_64.
- macOS ARM64.
- macOS x86_64 where available.

Add other architectures and BSD environments when reliable test infrastructure exists.

Separate compilation tests from runtime integration tests.

A successful build does not establish full platform compatibility.

---

# 11. DEVELOPMENT ROADMAP

## Phase 0 — Research and Architecture

- Research native APIs.
- Evaluate OS restrictions.
- Define platform abstraction.
- Finalize domain models.
- Document architectural decisions.

## Phase 1 — Repository Foundation

- Cargo workspace.
- Rust toolchain.
- Lint configuration.
- Error handling.
- Logging.
- CI.
- Documentation.

## Phase 2 — Core and Platform Backends

- Process management.
- Memory region inspection.
- Native process handles.
- Memory reading.
- Capability detection.

## Phase 3 — Scanner Engine

- Typed scanning.
- First scan.
- Next scan.
- Pattern scanning.
- Parallel scanning.

## Phase 4 — Memory Editor

- Typed memory writing.
- Raw byte writing.
- Address validation.
- Write verification.
- Error handling.

## Phase 5 — Freeze Engine

- Freeze entry management.
- Scheduler.
- Update intervals.
- Monitoring.
- Cancellation.
- Process lifecycle handling.

## Phase 6 — Protection Manager

- Protection inspection.
- Protection model.
- Supported protection changes.
- Restoration tracking.
- Error handling.

## Phase 7 — Pointer Scanner

- Pointer candidate detection.
- Pointer path representation.
- Multi-level resolution.
- Path validation.
- Snapshot-based revalidation.

## Phase 8 — Snapshot and Monitoring

- Snapshot creation.
- Serialization.
- Comparison.
- Real-time memory monitor.

## Phase 9 — CLI and TUI

- Process manager.
- Scanner.
- Editor.
- Freeze manager.
- Protection manager.
- Pointer scanner.
- Snapshot interface.

## Phase 10 — Optimization and Release

- Benchmarking.
- Cross-platform validation.
- Security audit.
- Documentation.
- Release preparation.

---

# 12. ACCEPTANCE CRITERIA

MemForge v1.0 must satisfy:

- Native backends for Windows, Linux, and macOS.
- Working process enumeration.
- Working memory region inspection.
- Typed memory scanning.
- First and subsequent scans.
- Array of Bytes scanning.
- Authorized memory writing.
- Functional value freezing.
- Protection inspection.
- Supported protection modification.
- Pointer candidate discovery.
- Multi-level pointer path resolution.
- Pointer path validation.
- Snapshot creation and comparison.
- Real-time monitoring.
- CLI functionality.
- TUI functionality.
- Cross-platform integration tests.
- Documented platform restrictions.

A feature must not be marked supported simply because its interface exists.

---

# 13. DEFINITION OF DONE

Every feature must include:

- Implementation.
- Unit tests.
- Integration tests where applicable.
- Error handling.
- Documentation.
- Platform compatibility verification.
- Updated requirement tracking.

Use these statuses:

- Pending.
- In Progress.
- Blocked.
- Implemented.
- Verified.

Implemented and Verified are separate states.

---

# 14. DOCUMENTATION REQUIREMENTS

Maintain:

```text
docs/
├── PRD.md
├── architecture.md
├── platform-support.md
├── memory-model.md
├── security-model.md
├── roadmap.md
├── user-guide.md
├── developer-guide.md
├── pointer-scanning.md
├── freeze-engine.md
└── adr/
```

The PRD is the primary product specification.

Architecture documents describe technical implementation.

Roadmap documents track execution.

All documentation must reflect the actual codebase.

---

# 15. ENGINEERING EXECUTION POLICY

Act as a senior Rust systems engineer.

The PRD is an active engineering specification, not a read-only document.

Mandatory workflow:

1. Audit the existing repository.
2. Read all existing documentation.
3. Compare the current codebase against the PRD.
4. Create a requirement traceability matrix.
5. Identify missing and incomplete features.
6. Build an implementation plan.
7. Implement incrementally.
8. Test every completed feature.
9. Update documentation.
10. Continue to the next incomplete requirement.

Never recreate existing work blindly.

Never claim a feature is implemented without actual code.

Never claim a feature is verified without test evidence.

Avoid premature optimization and unnecessary abstraction.

Use:

```bash
cargo fmt --all
cargo check --workspace
cargo clippy --workspace --all-targets
cargo test --workspace
```

Run platform-specific tests in the appropriate environment.

Maintain Git commits for logically complete implementation milestones.

---

# 16. INITIAL EXECUTION INSTRUCTIONS

Repository:

`D:\coding\memforge`

The repository was initialized from scratch.

First, audit the current repository.

Do not assume that all files are empty or that previous work does not exist.

Then:

1. Inspect Cargo workspace configuration.
2. Inspect source directories.
3. Inspect current documentation.
4. Check Git status and commit history.
5. Identify existing implementations.
6. Compare against this PRD.
7. Create a progress report.
8. Update the project documentation to this new PRD.
9. Implement the next incomplete architectural phase.

Do not jump directly into memory writing, freezing, or pointer scanning before establishing reliable process and memory access abstractions.

Start with the core architecture and native backends.

Implement features in dependency order.

The final objective is to build MemForge into a complete, maintainable, cross-platform process memory inspection and manipulation toolkit in Rust.

**MemForge is not merely a memory reader. It is a complete memory analysis and editing environment.**

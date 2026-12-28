# MEMFORGE

## Product Requirements Document (PRD) & Engineering Specification

> **Note:** this document was delivered in two parts. Part 1 ends partway
> through section 3.3 and part 2 starts at section 3.4, so the end of section
> 3.3 is missing.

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

> *The rest of section 3.3 is missing from the source.*

---

# MEMFORGE — PRD CONTINUATION
## Part 2: Functional Requirements, Architecture, Engineering & Implementation

**Repository:** `D:\coding\memforge`  
**Project:** MemForge  
**Language:** Rust  
**Interface:** CLI + TUI  
**Target Platforms:** Windows, Linux, macOS, BSD, Android (extended support)

---

# 3.4 Memory Pattern Scanner

Implement a byte-pattern scanning subsystem.

### Supported Patterns

- Exact hexadecimal byte sequences.
- Wildcard bytes (`??`).
- Partial wildcard patterns.
- Multiple pattern matching.
- Pattern matching across chunk boundaries.

Example:

```text
48 8B ?? ?? 89 45
```

### Requirements

- Implement efficient pattern matching.
- Avoid unnecessary buffer allocations.
- Support large memory regions.
- Correctly handle chunk boundaries.
- Provide match addresses and offsets.
- Support cancellation.
- Report scan progress.

Evaluate algorithms such as:
- Boyer-Moore-Horspool.
- SIMD-assisted matching.
- Standard optimized byte-window scanning.

Do not implement complex algorithms without benchmarking evidence.

---

# 3.5 Memory Snapshot System

Create a snapshot subsystem for persistent memory inspection.

### Snapshot Operations

- Create snapshot.
- Load snapshot.
- Compare snapshots.
- Export snapshot.
- Validate snapshot integrity.
- Inspect snapshot metadata.

### Snapshot Metadata

Each snapshot should contain:

```text
SnapshotMetadata
├── format_version
├── timestamp
├── process_id
├── process_name
├── process_architecture
├── operating_system
├── target_metadata
├── captured_regions
└── integrity_hash
```

### Comparison Capabilities

- Detect changed bytes.
- Detect unchanged bytes.
- Detect added memory mappings.
- Detect removed memory mappings.
- Compare selected regions.
- Generate comparison summaries.

### Storage Requirements

- Versioned binary format.
- Bounded memory usage.
- Optional compression.
- Integrity verification.
- Corrupted snapshot detection.
- Backward compatibility strategy.

Evaluate CBOR, MessagePack, and custom binary serialization.

Document the format decision in an ADR.

---

# 3.6 Process Monitoring

Provide a process monitoring subsystem.

Features:

- Detect process termination.
- Detect process restart.
- Track process metadata changes.
- Detect memory mapping changes where supported.
- Monitor scanning target availability.

Do not assume PID uniquely identifies a process over time.

Use additional process identity information, such as creation timestamp or platform-specific process identity, to prevent accidental attachment to a different process after PID reuse.

---

# 3.7 Memory Modification — Future Scope

Memory modification is explicitly excluded from the initial MVP.

The architecture may reserve an extension point for future authorized debugging integrations.

Requirements:

- Never bypass OS security restrictions.
- Never inject code into processes.
- Never silently escalate privileges.
- Never implement persistence mechanisms.
- Never implement arbitrary memory manipulation in the initial release.

The first release must remain read-only.

---

# 4. SYSTEM ARCHITECTURE

## 4.1 Workspace Design

Use a Cargo workspace with modular crates.

Proposed structure:

```text
memforge/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── .gitignore
├── README.md
├── LICENSE
├── CONTRIBUTING.md
├── SECURITY.md
│
├── docs/
│   ├── PRD.md
│   ├── architecture.md
│   ├── platform-support.md
│   ├── memory-model.md
│   ├── security-model.md
│   ├── roadmap.md
│   └── adr/
│
├── crates/
│   ├── memforge-core/
│   ├── memforge-scanner/
│   ├── memforge-snapshot/
│   ├── memforge-platform/
│   ├── memforge-platform-windows/
│   ├── memforge-platform-linux/
│   ├── memforge-platform-macos/
│   ├── memforge-platform-bsd/
│   ├── memforge-cli/
│   └── memforge-tui/
│
├── tests/
│   ├── fixtures/
│   ├── integration/
│   └── cross-platform/
│
└── .github/
    └── workflows/
        ├── ci.yml
        └── release.yml
```

This is a proposed structure, not a requirement to create empty crates immediately.

Create crates when their responsibilities and dependencies are justified.

## 4.2 Dependency Rules

Enforce the following dependency direction:

```text
CLI / TUI
    |
    v
Application Services
    |
    +---- Scanner
    |
    +---- Snapshot
    |
    +---- Core
    |
    v
Platform Abstraction
    |
    +---- Windows Backend
    +---- Linux Backend
    +---- macOS Backend
    +---- BSD Backend
```

Rules:

1. Core must never depend on platform-specific implementations.
2. Scanner must never directly call operating system APIs.
3. Snapshot must not depend on CLI or TUI.
4. Platform implementations must not depend on presentation layers.
5. CLI and TUI must use the same application services.
6. Avoid circular dependencies.
7. Avoid unnecessary abstraction layers.

## 4.3 Core Domain Models

Define shared models for:

- ProcessInfo
- ProcessId
- ProcessIdentity
- ProcessArchitecture
- MemoryRegion
- MemoryAddress
- MemoryPermissions
- MemoryState
- MemoryType
- MemoryDataType
- ScanQuery
- ScanResult
- ScanStatistics
- SnapshotMetadata
- PlatformCapabilities

Use strongly typed structures instead of passing primitive values everywhere.

Memory addresses must be architecture-aware.

Never assume all target processes use 64-bit addresses.

## 4.4 Platform Backend Interface

Define a platform-independent contract.

Conceptual example:

```rust
pub trait MemoryBackend {
    fn enumerate_processes(
        &self,
    ) -> Result<Vec<ProcessInfo>>;

    fn inspect_process(
        &self,
        pid: ProcessId,
    ) -> Result<ProcessInfo>;

    fn enumerate_regions(
        &self,
        pid: ProcessId,
    ) -> Result<Vec<MemoryRegion>>;

    fn read_memory(
        &self,
        pid: ProcessId,
        address: MemoryAddress,
        size: usize,
    ) -> Result<MemoryReadResult>;

    fn capabilities(
        &self,
    ) -> PlatformCapabilities;
}
```

Treat this as a starting point.

Refine the contract based on actual operating system behavior.

Consider:

- Process handle lifecycle.
- Partial memory reads.
- Process termination.
- Permission failures.
- Target architecture.
- Thread safety.
- Platform-specific error reporting.

Avoid forcing incompatible operating system semantics into a single misleading abstraction.

---

# 5. PLATFORM IMPLEMENTATION REQUIREMENTS

## 5.1 Windows Backend

Target:

- Windows 10.
- Windows 11.
- x86_64.
- ARM64 where APIs and dependencies permit.

Native integration:

- Tool Help APIs or equivalent process enumeration.
- OpenProcess.
- VirtualQueryEx.
- ReadProcessMemory.
- GetLastError.

Requirements:

- Enumerate processes.
- Retrieve process metadata.
- Inspect virtual memory regions.
- Read authorized memory.
- Handle access-denied errors.
- Handle terminated processes.
- Handle architecture differences.

Keep Windows FFI isolated in the Windows backend.

## 5.2 Linux Backend

Target:

- Major Linux distributions.
- x86_64.
- ARM64.

Native integration:

- `/proc/<pid>/stat`
- `/proc/<pid>/status`
- `/proc/<pid>/maps`
- `process_vm_readv`
- Appropriate libc interfaces.

Requirements:

- Parse process metadata safely.
- Inspect memory mappings.
- Respect ptrace access restrictions.
- Handle Yama and other security policies.
- Handle missing or inaccessible procfs entries.
- Handle process termination during inspection.

Do not assume `/proc` is always mounted or fully accessible.

## 5.3 macOS Backend

Target:

- Intel Macs.
- Apple Silicon Macs.

Native integration:

- Mach task APIs.
- Mach VM inspection APIs.
- libproc where appropriate.

Requirements:

- Enumerate processes.
- Retrieve process metadata.
- Inspect virtual memory regions.
- Read memory when authorized.
- Handle task port permission restrictions.
- Handle SIP and hardened runtime limitations.
- Handle architecture differences.

Do not promise access to protected processes.

## 5.4 BSD Backend

Target systems:

- FreeBSD.
- OpenBSD.
- NetBSD.

Research each operating system independently.

Do not assume that all BSD variants expose identical process inspection APIs.

Implement only verified capabilities.

Unsupported operations must return explicit capability errors.

## 5.5 Android Backend

Android is an extended target.

Consider:

- Android application sandboxing.
- SELinux.
- Process ownership restrictions.
- `/proc` visibility restrictions.
- ARM64 architecture.
- NDK compatibility.

Android support must initially focus on process metadata and supported inspection capabilities.

Do not promise unrestricted cross-process memory inspection.

---

# 6. TECHNICAL STACK

## 6.1 Primary Language

Rust stable.

Use idiomatic Rust and minimize unsafe code.

All unsafe operations must include safety documentation.

## 6.2 Recommended Dependencies

| Category | Library |
|---|---|
| CLI | clap |
| TUI | ratatui |
| Terminal | crossterm |
| Parallelism | rayon |
| Serialization | serde |
| Errors | thiserror |
| Application errors | anyhow |
| Logging | tracing |
| Testing | proptest |
| Benchmarking | criterion |
| Async runtime | tokio, only if justified |
| Windows API | windows |
| Unix interfaces | libc |
| Snapshot format | Evaluate CBOR / MessagePack |

Before introducing a dependency:

1. Verify maintenance status.
2. Verify supported platforms.
3. Check license compatibility.
4. Evaluate alternatives.
5. Justify its inclusion.

---

# 7. SECURITY MODEL

Security is a mandatory architectural concern.

## 7.1 Default Security Policy

- Read-only by default.
- No arbitrary remote process writes.
- No code injection.
- No privilege escalation.
- No security boundary bypass.
- No stealth mechanisms.
- No persistence mechanisms.
- No automatic collection of sensitive memory data.

## 7.2 Memory Safety

Validate:

- Address ranges.
- Integer conversions.
- Address arithmetic.
- Buffer sizes.
- Memory region boundaries.
- Pointer widths.
- Partial read lengths.

Never trust metadata returned by another process without validation.

## 7.3 Snapshot Security

Snapshots may contain sensitive data.

Implement:

- Explicit capture scope.
- Export confirmation.
- File permission awareness.
- Integrity validation.
- Safe temporary file handling.
- No raw memory logging.

Do not claim that hashing alone provides confidentiality.

---

# 8. PERFORMANCE REQUIREMENTS

The scanning engine must support large memory regions efficiently.

## 8.1 Optimization Strategy

- Chunk-based reading.
- Reusable buffers.
- Bounded memory allocation.
- Parallel scanning.
- Efficient byte comparison.
- Cancellation tokens.
- Progress reporting.
- Avoid unnecessary data copies.

## 8.2 Benchmark Requirements

Benchmark:

- Sequential scanning.
- Parallel scanning.
- Different chunk sizes.
- Different data types.
- Pattern matching.
- Snapshot serialization.
- Snapshot comparison.

Measure:

- Throughput.
- Total scan duration.
- Peak memory usage.
- CPU utilization.
- Allocation count where practical.

Do not optimize based on assumptions.

Use benchmark results to justify performance decisions.

---

# 9. CLI SPECIFICATION

The CLI should be predictable and script-friendly.

Proposed commands:

```bash
memforge
memforge --version
memforge --help

memforge capabilities

memforge process list
memforge process inspect <PID>

memforge memory regions <PID>

memforge scan <PID>

memforge snapshot create <PID>
memforge snapshot inspect <FILE>
memforge snapshot compare <FILE_A> <FILE_B>

memforge tui
```

## 9.1 CLI Requirements

- Consistent command naming.
- Useful help messages.
- Structured error messages.
- Exit codes.
- Optional JSON output.
- Progress reporting.
- Graceful cancellation with Ctrl+C.

## 9.2 Output Formats

Support:

- Human-readable terminal output.
- JSON for scripting and automation.

Keep machine-readable output stable and versioned where appropriate.

---

# 10. TUI SPECIFICATION

Use Ratatui and Crossterm.

## 10.1 Main Navigation

Main interface:

```text
MemForge
├── Processes
├── Memory Inspector
├── Scanner
├── Snapshots
├── Platform Capabilities
└── Settings
```

## 10.2 Process Browser

Display:

- PID.
- Process name.
- Architecture.
- Owner where available.
- Inspection availability.

Provide filtering and sorting.

## 10.3 Memory Inspector

Display:

- Address.
- Region size.
- Permissions.
- Memory type.
- State.
- Backing module.

Support region filtering.

## 10.4 Scanner Interface

Display:

- Selected process.
- Selected data type.
- Comparison operation.
- Search value.
- Scan progress.
- Number of results.
- Scan duration.

Support scan cancellation.

## 10.5 Snapshot Interface

Display:

- Snapshot name.
- Capture time.
- Target process.
- Region count.
- File size.
- Integrity status.

## 10.6 UX Requirements

- Keyboard-driven navigation.
- Consistent keybindings.
- Responsive layout.
- Clear loading states.
- No blocking UI operations.
- Accessible terminal colors.
- Useful error messages.

---

# 11. TESTING STRATEGY

Testing is mandatory across all implementation phases.

## 11.1 Unit Testing

Test:

- Address arithmetic.
- Endianness.
- Data conversion.
- Floating-point comparison.
- Pattern matching.
- Memory range validation.
- Snapshot serialization.
- Snapshot comparison.
- Capability detection.

## 11.2 Integration Testing

Create a dedicated memory fixture process.

The fixture must:

- Allocate known memory buffers.
- Populate deterministic test values.
- Expose predictable patterns.
- Support controlled memory changes.
- Exit gracefully.

The test suite must inspect only this controlled fixture.

Test:

- Process enumeration.
- Region enumeration.
- Authorized memory reads.
- First scan.
- Next scan.
- Pattern matching.
- Snapshot comparison.
- Process termination.

## 11.3 Cross-Platform CI

Use GitHub Actions.

Target matrix:

| OS | Architecture |
|---|---|
| Windows | x86_64 |
| Windows | ARM64 where runner availability permits |
| Linux | x86_64 |
| Linux | ARM64 where runner availability permits |
| macOS | x86_64 |
| macOS | ARM64 |

Add BSD CI only when suitable runners or reliable test environments are available.

Separate:

- Compile checks.
- Unit tests.
- Integration tests.
- Platform-specific tests.
- Benchmarks.

Do not treat compilation as proof of runtime compatibility.

---

# 12. DEVELOPMENT ROADMAP

## Phase 0 — Architecture Research

Tasks:

- Analyze OS memory APIs.
- Investigate platform limitations.
- Finalize domain models.
- Define capability contracts.
- Evaluate dependencies.
- Document architectural decisions.

Deliverables:

- Architecture document.
- Platform feasibility matrix.
- ADR documents.
- Final workspace proposal.

## Phase 1 — Repository Foundation

Tasks:

- Initialize Cargo workspace.
- Configure Rust toolchain.
- Add workspace dependencies.
- Configure linting.
- Establish error handling.
- Add logging.
- Configure GitHub Actions.
- Add documentation structure.

Deliverable:

A clean, compilable Rust workspace.

## Phase 2 — Core Domain

Tasks:

- Process models.
- Memory address abstraction.
- Memory region models.
- Permission models.
- Capability models.
- Shared error definitions.

Deliverable:

Platform-independent core crate.

## Phase 3 — Native Backends

Implementation order:

1. Windows.
2. Linux.
3. macOS.
4. BSD.
5. Android feasibility.

Deliverable:

Verified process and memory inspection implementations.

## Phase 4 — Scanner Engine

Tasks:

- Typed scanning.
- Comparison operations.
- First scan.
- Next scan.
- Pattern scanning.
- Parallel processing.
- Cancellation.
- Progress reporting.

Deliverable:

Functional read-only scanner.

## Phase 5 — Snapshot Engine

Tasks:

- Snapshot format.
- Serialization.
- Deserialization.
- Integrity validation.
- Snapshot comparison.
- Version compatibility.

Deliverable:

Persistent snapshot workflow.

## Phase 6 — CLI

Tasks:

- Process commands.
- Memory commands.
- Scanner commands.
- Snapshot commands.
- JSON output.

Deliverable:

Scriptable command-line application.

## Phase 7 — TUI

Tasks:

- Navigation.
- Process browser.
- Memory inspector.
- Scanner workspace.
- Snapshot browser.
- Capability viewer.

Deliverable:

Interactive terminal application.

## Phase 8 — Stabilization

Tasks:

- Benchmarking.
- Cross-platform testing.
- Security audit.
- Documentation.
- Error handling.
- Release preparation.

Deliverable:

MemForge v0.1.0.

---

# 13. ACCEPTANCE CRITERIA

The initial release must satisfy:

1. Windows, Linux, and macOS have actual backend implementations.
2. Core compiles independently of native OS APIs.
3. Process enumeration works on verified platforms.
4. Memory region inspection works where permitted.
5. Authorized memory reads work against controlled fixtures.
6. Typed scans return correct addresses.
7. First and subsequent scans work correctly.
8. Pattern matching supports wildcards.
9. Snapshot creation and comparison work.
10. Large scans use bounded memory.
11. Scan cancellation works.
12. CLI provides actionable errors.
13. TUI remains responsive.
14. Platform capability reporting is accurate.
15. CI validates all available target environments.
16. Documentation does not claim unimplemented features.

---

# 14. DEFINITION OF DONE

A feature is not complete merely because the code compiles.

Every feature must include:

- Implementation.
- Unit tests.
- Integration tests where applicable.
- Error handling.
- Documentation.
- Platform compatibility assessment.
- Code review.
- Updated changelog when appropriate.

A platform is not considered supported until its actual implementation has passed relevant tests.

---

# 15. ENGINEERING EXECUTION RULES

Act as a senior Rust systems engineer.

Follow these principles:

1. Audit before modifying.
2. Preserve existing working code.
3. Never overwrite existing work without justification.
4. Do not generate the entire project in one pass.
5. Implement one phase at a time.
6. Validate after each meaningful change.
7. Run cargo fmt.
8. Run cargo check.
9. Run cargo clippy.
10. Run relevant cargo tests.
11. Document unsafe code.
12. Avoid unnecessary dependencies.
13. Avoid premature optimization.
14. Do not fabricate test results.
15. Do not claim cross-platform support without evidence.

For every completed phase, report:

- Files created.
- Files modified.
- Architectural decisions.
- Commands executed.
- Test results.
- Known limitations.
- Remaining tasks.

If a requirement conflicts with actual OS behavior, explain the conflict and propose an alternative instead of implementing a misleading abstraction.

---

# 16. IMMEDIATE EXECUTION TASK

The repository is located at:

`D:\coding\memforge`

The repository was created from scratch.

Some foundational work may already exist from previous implementation attempts.

Before continuing:

1. Inspect the complete repository.
2. Read existing Cargo manifests.
3. Inspect the current source tree.
4. Review existing documentation.
5. Check Git status and commit history.
6. Identify completed and incomplete requirements.
7. Compare the implementation against this PRD.

Do not recreate existing files blindly.

Produce an implementation status report.

Then:

- Complete the missing repository foundation.
- Resolve architectural inconsistencies.
- Finalize the core workspace structure.
- Implement only the next incomplete phase.
- Validate all changes.

**Do not jump ahead to scanner features before the core architecture and platform abstraction are sound.**

The final goal is a maintainable, genuinely cross-platform Rust systems programming application demonstrating expertise in operating system memory management, native APIs, concurrency, binary processing, and software architecture.

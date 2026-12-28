# MemForge

A cross-platform, read-only process memory scanner and inspector written in
Rust, for debugging and for learning how operating systems manage memory.

> **Status: early development.** The libraries can list processes and their
> memory regions, search memory for values and byte patterns, and save and compare
> snapshots, on Windows and Linux. The macOS backend is written but untested. There is no command-line
> program yet. See the [roadmap](docs/roadmap.md) for what is done and what comes
> next.

## Goals

- List processes and the layout of their address space.
- Search memory for typed values and byte patterns, and narrow the results
  down over several scans.
- Save and compare snapshots.
- State openly what each operating system does and does not allow.

MemForge only reads. It does not write to other processes, inject code, raise
its own privileges or work around OS protections.

## Building

You need a stable Rust toolchain, version 1.88 or newer.

```sh
cargo build
cargo test
```

A small example shows what the backend sees on your system:

```sh
cargo run -p memforge-platform --example inspect           # processes
cargo run -p memforge-platform --example inspect -- <PID>  # memory regions
```

## Layout

| Path | Contents |
|---|---|
| `crates/memforge-core` | Processes, addresses, regions, capabilities and the backend contract. No OS code and no `unsafe`. |
| `crates/memforge-platform` | Selects the backend for the current OS |
| `crates/memforge-platform-windows`, `-linux`, `-macos` | The backends |
| `crates/memforge-scanner` | Typed scans over several stages and byte pattern search |
| `crates/memforge-snapshot` | Snapshot files and their comparison |
| `tests/integration` | Tests against a process with known memory contents |
| `docs` | Requirements, architecture and decision records |

More crates are added when there is code to put in them. The planned structure
is described in the [architecture document](docs/architecture.md).

## Documentation

- [Product requirements](docs/PRD.md)
- [Architecture](docs/architecture.md) and [decision records](docs/adr/README.md)
- [Platform support](docs/platform-support.md)
- [Memory model](docs/memory-model.md)
- [Snapshot format](docs/snapshot-format.md)
- [Security model](docs/security-model.md)
- [Roadmap and status](docs/roadmap.md)
- [Contributing](CONTRIBUTING.md)

## Responsible use

Inspect only processes that you own or have permission to examine.

## License

[MIT](LICENSE)

# MemForge

A cross-platform, read-only process memory scanner and inspector written in
Rust, for debugging and for learning how operating systems manage memory.

> **Status: early development.** Only the platform-independent domain model
> exists. MemForge cannot inspect a process yet, and there is no command-line
> program to run. See the [roadmap](docs/roadmap.md) for what is done and what
> comes next.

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

## Layout

| Path | Contents |
|---|---|
| `crates/memforge-core` | Processes, addresses, regions, capabilities and the backend contract. No OS code and no `unsafe`. |
| `docs` | Requirements, architecture and decision records |

More crates are added when there is code to put in them. The planned structure
is described in the [architecture document](docs/architecture.md).

## Documentation

- [Product requirements](docs/PRD.md)
- [Architecture](docs/architecture.md) and [decision records](docs/adr/README.md)
- [Platform support](docs/platform-support.md)
- [Memory model](docs/memory-model.md)
- [Security model](docs/security-model.md)
- [Roadmap and status](docs/roadmap.md)
- [Contributing](CONTRIBUTING.md)

## Responsible use

Inspect only processes that you own or have permission to examine.

## License

[MIT](LICENSE)

# MemForge

A cross-platform process memory scanner, inspector and editor written in Rust, for debugging and for learning how operating systems manage memory.

> **Status: early development.** The `memforge` program works on Windows and
> Linux. On macOS it passes the tests as root, but nobody has used it there yet. See the
> [roadmap](docs/roadmap.md) for what is done and what comes next.

## Goals

- List processes and the layout of their address space.
- Search memory for typed values and byte patterns, and narrow the results
  down over several scans.
- Change values, with checks that keep a mistake from doing more harm than
  necessary.
- Freeze values, so that the process cannot change them for long.
- Change the protection of memory for a while, where the system allows it.
- Find a value again after a restart, through paths of pointers.
- Watch values as they change.
- Save and compare snapshots.
- Let an AI agent find and change values in processes that you choose.
- State openly what each operating system does and does not allow.

MemForge changes memory only when you ask it to. It does not inject code, raise
its own privileges or work around OS protections.

## Building

You need a stable Rust toolchain, version 1.88 or newer.

```sh
cargo build
cargo test
```

The program is then at `target/debug/memforge`. To install it from the source:

```sh
cargo install --path crates/memforge-cli
```

## Using it

```sh
memforge-gui                                       # window
memforge tui                                       # terminal interface
memforge capabilities                              # what works on this system
memforge process list --filter firefox
memforge memory regions 1234 --writable
memforge scan 1234 --type i32 100 --interactive    # find a value step by step
memforge memory write 1234 0x7ff61a2b3c40 9999      # change it
memforge memory freeze 1234 0x7ff61a2b3c40 9999     # keep it that way
memforge memory watch 1234 0x7ff61a2b3c40           # see when it changes
memforge pointer scan 1234 0x7ff61a2b3c40 -o p.txt  # find it after a restart
memforge scan 1234 --pattern "48 8B ?? ?? 89 45"
memforge snapshot create 1234 --writable -o before.mfsnap
memforge snapshot compare before.mfsnap after.mfsnap
memforge mcp --allow game.exe --write              # for an AI agent
```

The [command line guide](docs/cli.md) covers conditions, JSON output and exit
codes. If access is denied, [platform support](docs/platform-support.md) explains
what your system requires.

## Layout

| Path | Contents |
|---|---|
| `crates/memforge-core` | Processes, addresses, regions, capabilities and the backend contract. No OS code and no `unsafe`. |
| `crates/memforge-platform` | Selects the backend for the current OS |
| `crates/memforge-platform-windows`, `-linux`, `-macos` | The backends |
| `crates/memforge-scanner` | Typed scans over several stages and byte pattern search |
| `crates/memforge-memory` | Checked changes to memory |
| `crates/memforge-freeze` | Keeps values from changing |
| `crates/memforge-monitor` | Follows values as they change |
| `crates/memforge-pointer` | Finds pointer paths and follows them |
| `crates/memforge-protection` | Changes the protection of memory and restores it |
| `crates/memforge-snapshot` | Snapshot files and their comparison |
| `crates/memforge-app` | Services that the interfaces share |
| `crates/memforge-cli` | The `memforge` program |
| `crates/memforge-tui` | The terminal interface |
| `crates/memforge-mcp` | The server for AI agents |
| `crates/memforge-gui` | The window |
| `tests/integration` | Tests against a process with known memory contents |
| `scripts` | Lists the licenses of the dependencies |
| `docs` | Requirements, architecture and decision records |

The [architecture document](docs/architecture.md) describes how they depend on
each other.

## Documentation

- [User guide](docs/user-guide.md), with an example from beginning to end
- [Command line guide](docs/cli.md)
- [Window](docs/gui.md)
- [Terminal interface](docs/tui.md)
- [AI agents](docs/mcp.md)
- [Pointer scanning](docs/pointer-scanning.md)
- [Product requirements](docs/PRD.md)
- [Architecture](docs/architecture.md) and [decision records](docs/adr/README.md)
- [Platform support](docs/platform-support.md)
- [Memory model](docs/memory-model.md)
- [Snapshot format](docs/snapshot-format.md)
- [Security model](docs/security-model.md) and [audit](docs/security-audit.md)
- [Performance](docs/performance.md)
- [Roadmap and status](docs/roadmap.md), [requirement tracking](docs/requirements.md),
  [test plan](docs/test-plan.md)
- [Developer guide](docs/developer-guide.md) and [contributing](CONTRIBUTING.md)

## Responsible use

Use MemForge only on processes that you own or have permission to examine. Do
not use it to gain an advantage in online games.

## License

[MIT](LICENSE)

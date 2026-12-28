<div align="center">

<img src="assets/logo.svg" alt="MemForge logo: a memory chip whose cells form an M" width="150">

# MemForge

**Find a value in a running program, change it, and keep it that way.**

A cross-platform process memory scanner, inspector and editor written in Rust,<br>
for debugging and for learning how operating systems manage memory.

[![CI](https://github.com/deriana/memforge/actions/workflows/ci.yml/badge.svg)](https://github.com/deriana/memforge/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/deriana/memforge?color=f4511e)](https://github.com/deriana/memforge/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-f4511e)](LICENSE)
![Rust 1.88 or newer](https://img.shields.io/badge/rust-1.88%2B-3a475c)
![Windows, Linux and macOS](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20macOS-3a475c)

[Download](#download) · [Quick start](#quick-start) · [What it does](#what-it-does) · [Platforms](#platforms) · [Documentation](#documentation)

</div>

---

> [!NOTE]
> **Early development.** Version 0.1.0 is the first one. See the [roadmap](docs/roadmap.md) for what is done and what comes next.

## See it work

A program shows the number 128. Search for it, let the number change, search again, and
one address is left:

```console
$ memforge scan 17316 -t i32 128 -w -o hp.results
ADDRESS         VALUE
0x0272b01c02f8  128
0x0272b02a02f8  128
0x0272b02a5a28  128
0x0272b02ace48  128
0x0272b02b5f44  128
0x7fffb62a8dc0  128
6 found in 444.0 KiB (867.6µs)

$ memforge scan 17316 --load hp.results 131
ADDRESS         VALUE
0x0272b02b5f44  131
1 found in 24 B (402.7µs)

$ memforge memory write 17316 0x0272b02b5f44 9999 --yes
changed 0x0272b02b5f44 from 131 to 9999
```

## What it does

| | |
|---|---|
| 🔎 **Scan** | Search for typed values or byte patterns, and narrow the results down step by step |
| ✏️ **Change** | Write values, with checks that keep a mistake from doing more harm than necessary |
| 🧊 **Freeze** | Keep values from changing, several at once |
| 🧭 **Find again** | Follow paths of pointers to the same value after a restart |
| 📈 **Watch** | See values as they change |
| 📸 **Compare** | Save snapshots of memory and list the differences |
| 🛡️ **Protect** | Change the protection of memory for a while, where the system allows it |
| 🤖 **AI agents** | Let an agent find and change values over MCP, only in processes that you choose |

## Choose your interface

| Interface | Start it with | Good for |
|---|---|---|
| [Window](docs/gui.md) | `memforge-gui` | Finding, changing, freezing and remembering a number with the mouse |
| [Terminal interface](docs/tui.md) | `memforge tui` | Everything, with the keyboard |
| [Command line](docs/cli.md) | `memforge --help` | Single steps and scripts, with `--json` |
| [MCP server](docs/mcp.md) | `memforge mcp --allow game.exe` | AI agents. They can only read, unless you add `--write` |

## Download

Version 0.1.0, also under [releases](https://github.com/deriana/memforge/releases/latest):

| System | x86_64 | ARM64 |
|---|---|---|
| **Windows** | **[Installer](https://github.com/deriana/memforge/releases/download/v0.1.0/MemForge-Setup-0.1.0.exe)** or [ZIP](https://github.com/deriana/memforge/releases/download/v0.1.0/memforge-v0.1.0-x86_64-pc-windows-msvc.zip) | [ZIP](https://github.com/deriana/memforge/releases/download/v0.1.0/memforge-v0.1.0-aarch64-pc-windows-msvc.zip) |
| **Linux**, window | **[AppImage](https://github.com/deriana/memforge/releases/download/v0.1.0/MemForge-0.1.0-x86_64.AppImage)** | Build it yourself |
| **Linux**, terminal | [Archive](https://github.com/deriana/memforge/releases/download/v0.1.0/memforge-v0.1.0-x86_64-unknown-linux-musl.tar.gz) | [Archive](https://github.com/deriana/memforge/releases/download/v0.1.0/memforge-v0.1.0-aarch64-unknown-linux-musl.tar.gz) |
| **macOS** | [Archive](https://github.com/deriana/memforge/releases/download/v0.1.0/memforge-v0.1.0-x86_64-apple-darwin.tar.gz) | Build it yourself |

The installer adds the window to the start menu and `memforge` to every new terminal. Make
the AppImage executable before you open it: `chmod +x MemForge-0.1.0-x86_64.AppImage`.

The files are not signed, so Windows and macOS warn about them. Compare them with
[SHA256SUMS](https://github.com/deriana/memforge/releases/download/v0.1.0/SHA256SUMS) if you want to be sure.

## Quick start

[Download](#download) MemForge, or build it yourself. For that, you need [Rust](https://rustup.rs) 1.88 or newer:

```sh
git clone https://github.com/deriana/memforge.git
cd memforge
cargo install --path crates/memforge-cli   # the memforge program
cargo install --path crates/memforge-gui   # the window
```

Then open the window with `memforge-gui`, or start in the terminal:

```sh
memforge capabilities                               # what works on this system
memforge process list --filter firefox
memforge scan 1234 --type i32 100 --interactive     # find a value step by step
```

<details>
<summary><b>More commands</b></summary>

```sh
memforge memory regions 1234 --writable
memforge memory write 1234 0x7ff61a2b3c40 9999      # change it
memforge memory freeze 1234 0x7ff61a2b3c40 9999     # keep it that way
memforge memory watch 1234 0x7ff61a2b3c40           # see when it changes
memforge pointer scan 1234 0x7ff61a2b3c40 -o p.txt  # find it after a restart
memforge scan 1234 --pattern "48 8B ?? ?? 89 45"
memforge snapshot create 1234 --writable -o before.mfsnap
memforge snapshot compare before.mfsnap after.mfsnap
```

</details>

The [user guide](docs/user-guide.md) has an example from beginning to end.

## Platforms

| | x86_64 | ARM64 | Good to know |
|---|:---:|:---:|---|
| **Windows** | ✅ | ✅ | Some programs need MemForge to run as administrator |
| **Linux** | ✅ | ✅ | The protection of other processes cannot be changed |
| **macOS** | ✅ | ✅ | Only tested as root |

✅ means that the tests pass there in CI. They use small programs of this project, so other
programs can still behave differently. If access is denied,
[platform support](docs/platform-support.md) explains what your system requires.

## Safe by design

- Memory changes only when you ask for it.
- No code injection, no hidden access, no raising of its own privileges, and no way around
  the protections of the operating system.
- Every address is checked before it is used, and unsafe code is limited to the backends.

More in the [security model](docs/security-model.md).

> [!IMPORTANT]
> Use MemForge only on processes that you own or have permission to examine. Do not use it
> to gain an advantage in online games.

## Documentation

| Using it | How it works | The project |
|---|---|---|
| [User guide](docs/user-guide.md) | [Architecture](docs/architecture.md) | [Roadmap](docs/roadmap.md) |
| [Command line](docs/cli.md) | [Decision records](docs/adr/README.md) | [Changelog](CHANGELOG.md) |
| [Window](docs/gui.md) | [Memory model](docs/memory-model.md) | [Product requirements](docs/PRD.md) |
| [Terminal interface](docs/tui.md) | [Snapshot format](docs/snapshot-format.md) | [Requirement tracking](docs/requirements.md) |
| [AI agents](docs/mcp.md) | [Security model](docs/security-model.md) | [Test plan](docs/test-plan.md) |
| [Pointer scanning](docs/pointer-scanning.md) | [Security audit](docs/security-audit.md) | [Developer guide](docs/developer-guide.md) |
| [Platform support](docs/platform-support.md) | [Performance](docs/performance.md) | [Contributing](CONTRIBUTING.md) |

## Development

```sh
cargo build
cargo test
```

<details>
<summary><b>Layout of the repository</b></summary>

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
| `assets` | The logo |

</details>

The [architecture document](docs/architecture.md) describes how the crates depend on each
other.

## License

[MIT](LICENSE)

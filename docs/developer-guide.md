# Developer guide

[Contributing](../CONTRIBUTING.md) has the rules for commits, branches and code.
This guide explains how to work on MemForge. Read the
[architecture](architecture.md) first.

## Building and testing

`rust-toolchain.toml` selects the toolchain. Nothing else has to be installed.

```sh
cargo test --workspace              # everything
cargo test -p memforge-scanner      # one crate
cargo run -p memforge-cli -- tui    # the program
```

The integration tests in `tests/integration` start `memforge-fixture`, a program
with known memory contents, and attach only to that. Two variables replace what
they use:

| Variable | Purpose |
|---|---|
| `MEMFORGE_FIXTURE` | Another build of the fixture, for example a 32-bit one |
| `MEMFORGE_CLI` | Another build of the program |

```sh
rustup target add i686-pc-windows-msvc
cargo build -p memforge-integration-tests --target i686-pc-windows-msvc
MEMFORGE_FIXTURE=target/i686-pc-windows-msvc/debug/memforge-fixture.exe \
  cargo test -p memforge-integration-tests
```

Crates above the backends are tested with `FakeProcess`, a process in memory that
can change, exit and lose memory at any moment. It is in
`crates/memforge-scanner/tests/common`, and `crates/memforge-app/tests/common` adds a
`Platform` with such processes.
The terminal interface is tested by pressing keys and reading the screen, see
`crates/memforge-tui/src/tests.rs`. The window is tested by clicking on the texts
that it draws, see `crates/memforge-gui/src/tests.rs`.

Backends for other systems can at least be compiled:

```sh
rustup target add aarch64-apple-darwin
cargo clippy --workspace --all-targets --target aarch64-apple-darwin
```

## Common changes

**A scan condition.** Add it to `Comparison` in `memforge-scanner`, with its text
form, and to `Condition`, which does the comparing. The interfaces get it from
there. Compare `cargo bench -p memforge-scanner` before and after, since the
comparison runs for every address.

**A data type.** Add it to `MemoryDataType` and `Value` in core. The compiler
points out the rest.

**A command.** Add the arguments to `args.rs` and a function to `commands` in
`memforge-cli`. Print through `Output`, which also replaces characters that could
control the terminal, and support `--json`.

**A backend.** Implement `Platform` and `ProcessMemory`, and `WritableMemory` and
`ProtectableMemory` if the system allows it. Report anything else as unsupported,
with the reason. All `unsafe` code belongs here, and each block needs a comment
that explains why it is sound.

## Files from outside

Snapshots, saved results and lists of paths may be damaged or made by an attacker.
A reader checks every length before it reserves memory, checks every address, and
limits the total size. Add a test with changed bytes for every new format.

## Performance

```sh
cargo bench -p memforge-scanner -- --save-baseline before
cargo bench -p memforge-scanner -- --baseline before
```

Close other programs, and repeat a surprising result. [Performance](performance.md)
has the numbers so far.

## Releasing

The steps are in the [roadmap](roadmap.md#before-a-release). A tag such as `v0.1.0`
starts the release workflow, which tests and builds every target and creates a
draft. A person checks and publishes it. Pushing a branch such as `release-0.1.0`
first does the same without a draft.

`installer\build.ps1` builds the installer for Windows and needs
[Inno Setup](https://jrsoftware.org/isinfo.php). `installer/build-appimage.sh` builds the
AppImage. Both write to `target/installer`.

Each of these files and each archive contains `THIRD-PARTY.txt` with the licenses of all packages in its
programs. To see it:

```sh
python scripts/third-party-licenses.py x86_64-pc-windows-msvc memforge-cli memforge-gui
```

Some packages come without a license file. They are listed with their
license and repository.

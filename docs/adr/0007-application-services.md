# 0007: Application services in a crate of their own

Status: accepted, 2026-12-28

## Context

The PRD wants the CLI and the TUI to use the same application services.
[ADR 0001](0001-grow-the-workspace-by-need.md) asks for a reason before a crate
is created. Both interfaces need to follow a process over time, to save and list
snapshots, and to print names that another process chose without letting it
control the terminal.

## Decision

`memforge-app` holds what both interfaces use. It knows nothing about arguments,
JSON or screens. Scanning and comparing stay in their own crates, which the
interfaces call directly. Wrapping them would only repeat their functions.

The CLI is a library with a small program around it. The integration tests can
then build the program themselves and run it.

Process monitoring (PRD 3.6) is part of the services. It asks the backend at an
interval, because the systems have no common way to be notified. A pid that
belongs to a new process counts as an exit. A restart is another run of the same
program that was not there before the exit.

## Consequences

- An event between two checks can be missed if it is undone by the next one.
- If a second instance of a program is started by hand after the first one
  exited, it is reported as a restart. The two cannot be told apart.
- `clap`, `ctrlc`, `serde_json` and `tracing-subscriber` are used only by the
  CLI.

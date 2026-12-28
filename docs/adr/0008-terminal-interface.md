# 0008: One background operation at a time in the terminal interface

Status: accepted, 2026-12-28

## Context

Scans and snapshots can take a long time, and the interface must respond
meanwhile. Results also have to fit the state in which they arrive: a scan that
ends after the user attached to another process would show wrong addresses.

## Decision

- `memforge-tui` uses `ratatui` with `crossterm`, which supports Windows, Linux
  and macOS without a C compiler. Default features that it does not need are
  turned off.
- State and drawing are separate. Threads send their results through a channel,
  and only the thread of the interface changes the state.
- There is one operation at a time. Another one has to wait or the first has to
  be cancelled. This makes results of an outdated state impossible.
- Watching the attached process is the exception. Its messages carry the number
  of the attachment and are dropped if there is a newer one.
- Access is only tried for the process that the user attaches to. Opening every
  process, including protected ones, is typical for malware and alarms security
  software.
- The interface is a library that `memforge tui` starts, so there is one program
  to install.

## Consequences

- A long scan blocks reading other memory until it is done or cancelled.
- Tests draw to memory and press keys, without a terminal. Starting and leaving
  a real terminal is not covered by them.
- A panic in a thread ends the program, because the terminal has been restored
  by then.

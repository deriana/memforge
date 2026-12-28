# 0004: No BSD backend yet

Status: accepted, 2026-12-28

## Context

The PRD lists FreeBSD, OpenBSD and NetBSD as extended targets. It asks to treat
each one separately, to implement only verified capabilities and to report
everything else as unsupported.

As far as we know, all three list processes and regions through `sysctl`, with
different structures and restrictions, and read memory through `ptrace`. Unlike
the calls used on the other platforms, `ptrace` has to attach to the target and
stop it. That changes the timing of the inspected program and conflicts with
the promise that MemForge only observes.

There is currently no BSD machine or CI runner to test on.

## Decision

The BSDs, like any other system without a backend, get a stand-in that reports
every capability as unsupported and returns an explicit error.

## Consequences

- MemForge compiles for FreeBSD but cannot do anything there.
- A backend for listing processes and regions can be added without a new
  decision once it can be tested on the system in question.
- Reading through `ptrace` needs a new record, because it changes what
  attaching does to the target.

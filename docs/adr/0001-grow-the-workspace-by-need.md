# 0001: Grow the workspace by need

Status: accepted, 2026-12-28

## Context

The PRD proposes ten crates and says that they are not required immediately.
Empty crates suggest features that do not exist and fix boundaries before there
is code to judge them by.

## Decision

A crate is created in the phase that first puts code into it. The workspace
starts with `memforge-core`, which holds the domain model and the backend
traits. The traits live there because both the backends and the engines need
them, and neither should depend on the other.

Core stays free of OS APIs. A backend gets its own crate, so that its native
dependencies are only built for its own platform.

## Consequences

- The repository never shows a component that does nothing.
- Dependency rules are enforced by Cargo: a crate cannot use what it does not
  declare.
- The proposed structure remains the plan. Deviating from it needs a new record.

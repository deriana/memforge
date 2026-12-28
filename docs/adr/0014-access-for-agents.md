# 0014: Agents reach chosen processes through a local MCP server

Status: accepted, 2026-12-28

## Context

An AI agent should be able to find and change a value without a person confirming
each step. Everywhere else, MemForge asks before it changes memory.

## Decision

- `memforge mcp` is part of the program and talks over the standard streams. It
  opens no port, so no other program on the network or the computer can use it.
- The user names the allowed processes when setting it up. The agent cannot add
  any, and it is not told whether others exist.
- Reading is the default. `--write` takes the place of the confirmations.
- A change needs the value that is there now. That catches addresses that are out
  of date, which is the most likely mistake of an agent. Freezing does not need
  it, because values that change all the time are what it is for.
- A search has an id that the agent passes on. The current protocol has no
  sessions, and one server can serve several conversations.
- The protocol is implemented directly on top of `serde_json`. The part that is
  needed is small, and a library would bring an asynchronous runtime with it.
- Both the protocol without a handshake, from 2026-07-28 on, and the older ones
  are supported, because clients change slowly.

## Consequences

- New versions of the protocol have to be added by hand.
- MemForge cannot tell whether the user agreed to a change. That is up to the
  program of the agent.
- Protections, snapshots and byte patterns are left out, as finding and changing a
  value does not need them.

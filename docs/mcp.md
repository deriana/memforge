# AI agents

With `memforge mcp`, an AI agent can find and change values by itself. It is a
server for the [Model Context Protocol](https://modelcontextprotocol.io), which
Claude Code and many other programs support.

It is off until you set it up. An agent only reaches the processes that you name,
and can only change memory if you add `--write`.

## Setting it up

The program of the agent starts MemForge. In Claude Code:

```sh
claude mcp add memforge -- D:\tools\memforge.exe mcp --allow game.exe --write
```

Programs with a configuration file usually want this:

```json
{
  "mcpServers": {
    "memforge": {
      "command": "D:\\tools\\memforge.exe",
      "args": ["mcp", "--allow", "game.exe", "--write"]
    }
  }
}
```

| Option | Meaning |
|---|---|
| `--allow <NAME>` | Processes with this name, as `memforge process list` shows it. Also applies after a restart |
| `--allow <PID>` | Only the process that has this pid when the server starts |
| `--write` | Values can be changed and frozen, without MemForge asking you |

`--allow` can be repeated. Then ask the agent for something like "The game shows
128 coins. Make it 9999." It will tell you when the number has to change in the
game, unless it can do that itself.

## Tools

| Tool | Purpose |
|---|---|
| `list_processes` | The allowed processes that are running |
| `start_scan`, `continue_scan`, `scan_results` | Search for a value step by step, with the [conditions](cli.md#finding-a-value) of the command line |
| `read_value` | Read a value now |
| `find_pointer_paths` | Find [paths](pointer-scanning.md) that work after a restart |
| `write_value` | Change a value, only with `--write` |
| `freeze_value`, `list_frozen`, `unfreeze_value` | Keep a value from changing, only with `--write` |

Byte patterns, snapshots and protections are not available to agents.

## What to keep in mind

- **What an agent reads goes to the provider of its model.** Do not allow programs
  that hold passwords or private data, such as a browser.
- With `--write`, a mistake of the agent can crash the program or damage what it
  saves. Save your work first. Many agent programs ask you before each use of a
  tool; whether they do is up to their settings.
- An agent has to name the current value to change it. If the memory holds
  something else by then, nothing is changed. Read-only and shared memory is
  refused.
- MemForge writes a line to the standard error for each change, without the values.
- Frozen values are let go when the agent's program closes MemForge.
- The two latest searches are kept. One can take up hundreds of megabytes.

## Protocol

Messages go over the standard streams. The versions 2026-07-28, 2025-11-25,
2025-06-18, 2025-03-26 and 2024-11-05 are supported. Requests are answered one
after the other, and a running search can be cancelled.

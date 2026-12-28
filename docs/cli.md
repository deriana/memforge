# Command line

`memforge --help` and `memforge <command> --help` describe every option.

| Command | Purpose |
|---|---|
| `memforge tui` | The [terminal interface](tui.md) |
| `memforge mcp` | A server for [AI agents](mcp.md) |
| `memforge capabilities` | What MemForge can do on this system |
| `memforge process list` | Running processes, with `--filter` and `--owner` |
| `memforge process inspect <PID>` | Details, and whether the process can be inspected |
| `memforge process watch <PID>` | Reports an exit and changes of the memory layout. With `--follow` it waits for the program to start again |
| `memforge memory regions <PID>` | Memory regions |
| `memforge memory read <PID> <ADDRESS>` | Memory as hexadecimal numbers |
| `memforge memory write <PID> <ADDRESS> <VALUE>` | Change a value in memory |
| `memforge memory freeze <PID> <ADDRESS> <VALUE>` | Keep a value from changing |
| `memforge memory watch <PID> <ADDRESS>...` | Report when values change |
| `memforge memory protect <PID> <ADDRESS> <RWX>` | Change the protection of memory |
| `memforge scan <PID> [CONDITION]` | Search for typed values |
| `memforge scan <PID> --pattern <BYTES>` | Search for byte patterns |
| `memforge pointer scan <PID> <ADDRESS>` | Find paths of pointers to an address |
| `memforge pointer check <PID> <FILE>` | Follow a list of paths again |
| `memforge pointer resolve <PID> <PATH>` | Show each step of a path |
| `memforge snapshot create <PID>` | Save memory to a file |
| `memforge snapshot inspect <FILE>` | Metadata and integrity |
| `memforge snapshot compare <OLD> <NEW>` | Differences |
| `memforge snapshot export <FILE> <RANGE> -o <OUT>` | Raw bytes of a part |

Region filters such as `--writable`, `--private`, `--protection r--` and
`--region <TEXT>` work for `memory regions`, `scan` and `snapshot create`. If
several are given, a region has to meet all of them.

## Addresses

An address is decimal, or hexadecimal with `0x`. The `memory` commands also take
a [pointer path](pointer-scanning.md#paths) such as `game.exe+0x1a40,0x10`, which
is followed once when the command starts. Such a path often keeps working after
the program was started again.

## Finding a value

```sh
memforge scan 1234 --type i32 100 --writable --interactive
```

The first scan looks for the value 100. Further conditions are then read from
the standard input, one per line, and each keeps only the results that meet it:

```text
decreased
< 50
unchanged
```

If the value is not known, start without a condition. Conditions are:

| Condition | Meaning |
|---|---|
| `100`, `= 100` | Equal. Floating-point numbers are compared exactly |
| `100 +- 0.5` | At most 0.5 away from 100 |
| `> 5`, `>= 5`, `< 5`, `<= 5` | Greater or less |
| `1..10` | Between, both ends included |
| `unknown` | Everything, only for the first scan |
| `increased`, `decreased`, `changed`, `unchanged` | Compared with the scan before |
| `increased by 5`, `decreased by 5 +- 0.5` | The same, by a known amount |

Byte arrays (`--type bytes`) and `--pattern` take hexadecimal digits, with `?`
for unknown ones: `48 8B ?? 0?`.

Conditions with `>` or `<` need quotes, because the shell would otherwise treat
them as redirections. So do those with spaces.

The type `ptr` is an unsigned integer as large as a pointer of the process, which
is `u32` or `u64`. All commands with a type accept it.

`--output` saves the results at the end, and `--load` goes on with them:

```sh
memforge scan 1234 --type f32 "100 +- 0.5" --writable -o health.results.txt
memforge scan 1234 --load health.results.txt "decreased by 5" -o health.results.txt --force
memforge scan 1234 --load health.results.txt      # only shows them
```

This works as long as the process is running, and with up to 10 million results.
The type, the regions and the alignment are those of the first scan.

## Changing a value

```sh
memforge memory write 1234 0x7ff61a2b3c40 9999 --type i32
```

The type has to be the one that the value was found with. MemForge shows the
current value and asks before it changes anything. In a script, `--yes` does
that. Then `--expect 128` is useful as well: the value is changed only if the
memory still holds 128, because addresses can be out of date.

- Memory that the process itself cannot write is refused, as is shared memory
  without `--allow-shared`.
- If the process replaces the new value right away, MemForge says so.
- A wrong change can crash the process or damage what it saves.

## Freezing a value

```sh
memforge memory freeze 1234 0x7ff61a2b3c40 9999 --type i32
```

If the process changes the value, MemForge writes it again. This goes on until
you press Ctrl+C or the process exits. `--interval` sets the time between two
looks in milliseconds, from 10 to 3600000. The other options are the ones of
`memory write`, apart from `--expect`.

`--also` freezes further values, and can be repeated:

```sh
memforge memory freeze 1234 0x7ff61a2b3c40 9999 --also 0x7ff61a2b3c44:f32=100
```

Without a type of its own, such a value has the one of `--type`. If one of the
values cannot be frozen, none of them is.

If a write fails, the reason is shown once and MemForge tries again. See the
[freeze engine](freeze-engine.md) for the details.

## Watching values

```sh
memforge memory watch 1234 health=0x7ff61a2b3c40 0x7ff61a2b3c44:f32
```

This shows the values, and then every change with its time in UTC until you press
Ctrl+C or the process exits. Nothing is written. An address can have a name in
front of it and a type behind it, also if it is a pointer path. `--type` sets the type of all others, and
`--length` how many bytes the type `bytes` has.

MemForge looks at the values every 250 milliseconds, or as often as `--interval`
says, from 10 to 3600000. A change that is undone before the next look is not
noticed. Memory that cannot be read is reported and tried again.

## Finding a value again after a restart

```sh
memforge pointer scan 1234 0x7ff61a2b3c40 -o paths.txt
```

This finds paths such as `game.exe+0x1a40,0x10,0x8` from the program to the
value. After the program was started again, follow them with its new pid:

```sh
memforge pointer check 5678 paths.txt
memforge pointer check 5678 paths.txt --target 0x1c2a3b4d5e8 -o better.txt
```

The first command lists the most common targets. Once you know which one holds
the value, the second one keeps only the paths that lead there. `--broken` also
shows the paths that lead nowhere, and why.

- If there are too many paths, use a smaller `--max-offset`, such as `512`, or
  `--module game.exe`.
- If there are none, try a higher `--depth`, or `--all-memory` to include
  pointers that the process cannot write.
- A snapshot file can take the place of the pid.
- Once you know a good path, you can use it in place of the address, as in
  `memforge memory write 5678 game.exe+0x1a40,0x10,0x8 9999`.

[Pointer scanning](pointer-scanning.md) explains how the search works and what it
misses.

## Changing the protection

```sh
memforge memory protect 1234 0x7ff61a2b3000 r-- --length 8K
```

The protection consists of `r`, `w` and `x`, with `-` for what is not allowed.
`none` forbids everything. An operating system can only protect whole pages,
usually 4 KiB, so more memory than asked for can be affected. MemForge shows
exactly what will change and asks first.

The old protection is restored when you press Ctrl+C. With `--keep`, MemForge
ends at once and leaves the change in place.

- MemForge does not make memory executable, and it does not make program code
  writable.
- Shared memory is only made writable with `--allow-shared`.
- A process crashes if it uses memory in a way that is no longer allowed.
- Linux does not offer this for other processes.

## Snapshots

Creating a snapshot has to be confirmed. In a script, `--yes` does that. See the
[security model](security-model.md#snapshots) for what such a file contains.

To find out what an action changes in a process, take one snapshot before and
one after it with the same region filters, and compare them.

## JSON

With `--json`, every result is one document on a line of its own:

```json
{"schema":1,"kind":"exported","data":{"file":"part.bin","file_size":4096}}
```

- `schema` rises if a change could break a script. New fields do not raise it.
- `kind` is one of `capabilities`, `processes`, `process`, `watch`, `regions`,
  `memory`, `memory_watch`, `written`, `freeze`, `protection`, `scan`,
  `pattern_scan`, `pointer_scan`, `pointer_check`, `pointer`, `snapshot`,
  `snapshot_created`, `comparison` and `exported`.
- Addresses, scanned values and start times are strings, because many JSON
  readers cannot hold every 64-bit number.
- What the system did not reveal is `null`.
- An error goes to the standard error as
  `{"schema":1,"error":{"kind":"process_not_found","message":"…"}}`. Wrong
  arguments are the exception and are reported as text.
- An interactive scan prints one document per condition. `process watch` and
  `memory watch` print one per event, `memory freeze` one whenever its status changes, and
  `memory protect` one for the change and one for its end.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success. A comparison that finds differences also counts as success |
| 1 | Another error, for instance from the operating system |
| 2 | Wrong arguments or input, or a limit was exceeded |
| 3 | Permission denied |
| 4 | The process does not exist, has exited or is a different one |
| 5 | A snapshot, a list of paths or saved results are damaged or unknown |
| 6 | Not supported on this system |
| 130 | Cancelled |

Ctrl+C cancels a running operation. No partial file is left behind, and an
interactive scan keeps its earlier results. `process watch`, `memory watch`,
`memory freeze` and `memory protect` end with code 0.

## Diagnostics

`-v` shows warnings and information about what happens internally, `-vv` and
`-vvv` show more. Memory contents never appear there.

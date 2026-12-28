# Freeze engine

Freezing keeps a value in the memory of a process at what the user chose. The
process can still change it, but MemForge puts it back shortly afterwards.

## Entries

Each frozen value is an entry with a process, an address, a typed value, an
interval and one of these states:

| State | Meaning |
|---|---|
| starting | Not looked at yet |
| holding | The memory holds the value, or it was just written |
| off | Turned off. The current value is still shown, but nothing is written |
| failed | The latest attempt failed. MemForge tries again after the interval |
| exited | The process is gone. The entry does nothing anymore |

When an entry is added, MemForge checks that the process is the intended one and
that the memory is writable. Two entries cannot cover the same bytes, because
they would undo each other.

## Schedule

One thread looks after all entries. It takes the one that has been due for the
longest time, reads the memory, and writes only if the value is a different one.
Because there is a single thread, writes never overlap.

The interval begins again when a look at the entry is over. If the process or
the system is slow, values are looked at less often, but no backlog builds up.

| Limit | Value |
|---|---|
| Interval | 10 ms to 1 hour, 100 ms unless changed |
| Entries | 1000 |
| Size of one value | 4096 bytes |

Holding one value with an interval of 10 ms took 0.17 s of processor time in 10
seconds on one Windows machine, including the start of the program.

## Writing

All writes go through `memforge-memory`, with the checks described in
[ADR 0009](adr/0009-writing-memory.md). Entries that are written shortly after
each other share a list of memory regions that is at most 100 ms old. The
operating system or the backend still respects the protection at the time of the
write.

## End

- The terminal interface removes all entries when the process is detached or
  another one is attached. The top line shows how many values are frozen.
- `memforge memory freeze` stops with Ctrl+C or when the process exits.
- Dropping the `Freezer` wakes the thread, waits for it and closes the
  processes. Nothing is written afterwards.
- The memory keeps the value it has at the end. The original one is not
  restored.

Turning an entry off or removing it does not wait, so a write that has already
begun still ends.

## Limits of the approach

The process sees its own value between a change and the next look. If it reads
the value again right after changing it, freezing does not help, however short
the interval is.

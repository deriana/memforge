# 0013: Scan results are saved as text for one run of a process

Status: accepted, 2026-12-28

## Context

The [PRD](../PRD.md) asks for saving and loading results. A search can take many
steps, and scripts want to do one step per command.

## Decision

- A file is text with a short head and one line for each result, with the address
  and the value. People can read it, and other tools can use it. The snapshot
  format was no option, because results are single values and not memory.
- The head holds the pid and the start time of the process. Results are only used
  with the same run of it, since addresses mean nothing in another one. Pointer
  paths are the way to find a value after a restart.
- Values are stored with every bit, also those that are not a number. Otherwise a
  scan for unchanged values would lose them.
- At most 10 million results are saved. After a scan for an unknown value there
  can be more, which have to be narrowed down first.
- There is no hash. The file is checked while it is read, and the next scan reads
  every address again.
- The first scan chooses the regions and the alignment. Both have no meaning when
  its results are loaded, so the command line refuses them there.

## Consequences

- A large file takes longer to read than a binary one would: 1.9 seconds for a
  scan that continues with 10 million results.
- The file contains values from the memory of the process. It is created like a
  snapshot, for the current user only on Unix, and `.gitignore` excludes it.

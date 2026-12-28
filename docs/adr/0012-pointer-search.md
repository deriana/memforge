# 0012: Pointer paths are searched backwards with a sorted index

Status: accepted, 2026-12-28

## Context

The [PRD](../PRD.md) asks for paths of several pointers that lead to an address,
without unbounded searches. Following every pointer forwards from the modules
visits most of the memory without ever getting near the target.

## Decision

- Memory is read once. All values that point to readable memory are kept in a
  list sorted by value, at 16 bytes each. The alternative, reading all memory
  again for each level, needs less space, but the process changes in between and
  the levels would not fit together.
- The search goes backwards from the target, one level at a time. Each place
  outside of the modules is used only in the first level that it appears in. All links
  to the level before are kept, so different ways of the same length are found. A base
  in a module can appear in every level, since the search ends there. At first it could
  not, and a short path that worked by chance then hid the longer, right one.
- Depth, offsets, pointers, links and paths are limited. Links are counted
  before memory is reserved for them.
- A path begins with the file name of a module and an offset, not with an
  address. Modules with the same name are not used, because the path would not
  say which one it means.
- Paths are stored as text, one on each line, so that people can read and edit
  the list.
- `SnapshotMemory` makes a snapshot readable like a process. Finding and
  following paths therefore works the same with both, and the snapshot format
  does not have to store pointers.

## Consequences

- The work grows with the number of pointers and not with the number of possible
  paths.
- A longer way through a place outside of the modules that also has a shorter one is
  missing.
- A snapshot is loaded into memory completely, up to 4 GiB.
- Module names and addresses in a list reveal which program was examined, but no
  contents of its memory.

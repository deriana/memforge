# 0016: The window remembers values by many paths

Status: accepted, 2026-12-28

## Context

A value has another address after each start of a program. Pointer paths solve this,
but a search finds hundreds of them, and some only work by chance. People who use the
window should not have to choose one.

## Decision

- The window saves up to 200 paths for a value: half from a search with few levels and
  large offsets, and half from one with more levels and small offsets.
- The place is where most paths lead. If no more than half of them agree, the window
  says so.
- Remembering a value again keeps only the paths that lead to it. New ones are searched
  if none does.
- A frozen value follows its paths, which are looked at twice a second. It is let go as
  soon as they lead elsewhere, and only frozen again at a place that more than half of
  the paths agree on.
- The file is a list of paths with a comment line before each value, so the other
  interfaces can read it. It contains no values.
- A file that cannot be read is never replaced.

## Consequences

- MemForge writes to the data folder of the user for the first time, but only after a
  click on "Save".
- For up to half a second after a program moved a value, a frozen value can still be
  written to the old place.
- Programs with the same name share a file.

# 0015: A window for one task

Status: accepted, 2026-12-28

## Context

The terminal interface has every function, but takes learning. Most people want to
find one number and change it, and expect a window with buttons.

## Decision

- `memforge-gui` leads through this one task and leaves everything else to the
  other interfaces.
- It is a program of its own. The command line stays small and can still be linked
  statically for Linux, which a window cannot.
- It uses egui, which is written in Rust, needs no browser and works on all three
  systems.
- It uses the same services as the other interfaces. The window only holds state.
- A click on "Change" is the confirmation, and the change can be undone. A second
  question would only be clicked away.
- The tests find texts in what is drawn and click on them, without opening a window.

## Consequences

- There are many more dependencies, but only this program contains them.
- Release archives for Linux do not contain it. There is an AppImage for x86_64 instead,
  which uses the graphics libraries of the system.
- The tests do not show whether it looks good or whether a graphics driver has
  problems with it.

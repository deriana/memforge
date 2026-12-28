# Security model

## What MemForge will not do

- Write to another process, or inject code into it.
- Raise its own privileges, or work around an OS protection. If access is
  denied, it says so and explains what the OS requires.
- Hide from the target or from security software.
- Install itself to run persistently.
- Collect or send memory contents on its own.

The backend contract in `memforge-core` has no operation that modifies a
process. `Capability::MemoryWriting` exists only so that a capability report
can state that writing is unsupported.

## Untrusted input

Another process controls everything MemForge reads from it, including its name,
its paths and the layout of its memory. It may be hostile. For that reason:

- Address arithmetic is checked, and impossible ranges are rejected when they
  are created.
- Conversions between integer sizes are checked.
- A read never returns more than the caller's buffer holds.
- `memforge-core` forbids `unsafe`. In the backends, each `unsafe` block has to
  state why it is sound.
- The backends ask the OS only for the access that reading requires.

Two rules apply to code that is still to be written:

- Names and paths must have control characters removed before they are printed,
  so that a process cannot send escape sequences to the terminal.
- A length from a snapshot file must not be used for an allocation before it
  has been checked.

## Snapshots

Snapshots are planned for phase 5. They will contain raw process memory, which
can include passwords, keys and personal data. Whoever can read the file can
read those secrets.

- The user chooses what is captured, and it is never the whole process silently.
- Files are created with access for the current user only, where the OS allows.
- An integrity hash detects damage. It does not keep the contents secret, and it
  does not prove who made the file.
- `.gitignore` excludes snapshot and session files.

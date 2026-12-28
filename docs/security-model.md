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

- A length from a snapshot file is checked before it is used for an allocation,
  and compressed data can only expand to a fixed size.

One rule applies to code that is still to be written:

- Names and paths must have control characters removed before they are printed,
  so that a process cannot send escape sequences to the terminal.

## Snapshots

Snapshots contain raw process memory, which can include passwords, keys and personal data. Whoever can read the file can
read those secrets.

- The caller chooses which regions are captured, up to a limit of 1 GiB unless
  it is raised.
- On Unix, files are created with access for the current user only. On Windows
  they inherit the access rights of the folder, so choose a private one.
- Contents go to a temporary file in the same folder first. If the capture
  fails or is cancelled, that file is deleted. If MemForge is killed, it stays
  behind as `.memforge-*.tmp`.
- The owner of the process is not recorded.
- An integrity hash detects damage. It does not keep the contents secret, and it
  does not prove who made the file.
- `.gitignore` excludes snapshot files.

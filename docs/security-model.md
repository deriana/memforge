# Security model

## What MemForge will not do

- Change another process without being asked to, or inject code into it.
- Change the protection of memory without saying so.
- Raise its own privileges, or work around an OS protection. If access is
  denied, it says so and explains what the OS requires.
- Hide from the target or from security software.
- Install itself to run persistently.
- Collect or send memory contents on its own.

## Changing memory

- Reading and writing are separate kinds of access. Whatever only reads cannot
  write, and on Windows it does not even ask for the right to.
- Every change has to be confirmed. A script does so with `--yes`, and
  `memforge mcp` needs `--write`. In the window, the button is the confirmation, and
  the change can be undone.
- Only memory that the process itself may write is changed. Shared memory needs
  a separate permission.
- The terminal interface refuses to write if the pid belongs to another process
  than the one that was scanned.
- The result is read back, and a failed or partial write is reported.
- A frozen value is confirmed once and then written repeatedly. The terminal
  interface shows how many there are, and all of them end when it detaches or
  closes.

[ADR 0009](adr/0009-writing-memory.md) explains the reasons and the gaps that
remain.

## AI agents

- The server only runs if the user sets it up, and only talks to the program that
  started it. It opens no port.
- An agent reaches the processes that the user named and no others. It cannot
  change the list, and every call checks it again.
- Without `--write` it can only read. With it, MemForge no longer asks, but still
  refuses read-only and shared memory, and a change that does not name the current
  value.
- What an agent reads usually goes to the provider of its model. MemForge cannot
  prevent that, so the user should not allow programs with private data.
- Arguments from an agent are untrusted input. Their size is limited, and unknown
  ones are refused.

[ADR 0014](adr/0014-access-for-agents.md) has the reasons.

## Changing the protection

- It is separate from writing, has to be confirmed and is shown while it lasts.
- MemForge does not make memory executable and does not make program code
  writable. That rules out injecting code this way.
- The old protection is restored at the end, unless the user asks to keep the
  change. That is not possible if MemForge is killed.

[ADR 0011](adr/0011-changing-protection.md) has the details.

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
- Pointers from another process are only followed into memory that is mapped, and
  searches have limits for depth and size.
- A length from a snapshot file is checked before it is used for an allocation,
  and compressed data can only expand to a fixed size.
- Saved scan results are checked line by line, and only used with the same run of
  the process.
- Control characters and marks that reverse the reading direction are replaced
  in all text for the terminal, so that a process cannot send escape sequences
  through its name. JSON output escapes control characters.

The [security audit](security-audit.md) lists what a review of the code found.

## Snapshots

Snapshots contain raw process memory, which can include passwords, keys and
personal data. Whoever can read the file can read those secrets.

- The user chooses which regions are captured, up to a limit of 1 GiB unless it
  is raised, and has to confirm the size. A script does so with `--yes`.
- On Unix, files are created with access for the current user only. On Windows
  they inherit the access rights of the folder, so choose a private one.
- Contents go to a temporary file in the same folder first. If the capture
  fails or is cancelled, that file is deleted. If MemForge is killed, it stays
  behind as `.memforge-*.tmp`.
- The owner of the process is not recorded.
- An integrity hash detects damage. It does not keep the contents secret, and it
  does not prove who made the file.
- The window saves names and pointer paths in the data folder of the user, but only
  after a click on "Save", and never the values.
- `.gitignore` excludes snapshot files and saved scan results. The latter contain
  the values that were found.

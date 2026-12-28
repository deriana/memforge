# Platform support

A platform counts as supported only after its backend has passed the
integration tests there. Compiling is not enough.

## Status

| Platform | Backend | Tested |
|---|---|---|
| Windows 11 x86_64 | yes | **yes**, with a 64-bit and a 32-bit target |
| Linux x86_64 | yes | **yes**, on Arch Linux under WSL 2 |
| Windows 10 | same as Windows 11 | no |
| Windows ARM64 | same as x86_64 | **yes**, in CI |
| Linux ARM64 | same as x86_64 | **yes**, in CI |
| macOS 15 on Intel, macOS 26 on Apple Silicon | yes | **yes**, in CI and only as root |
| Android ARM64 | the Linux backend | no, only compiled |
| FreeBSD, OpenBSD, NetBSD | none | reports every operation as unsupported |

CI tests Windows, Linux and macOS on x86_64 and ARM64 after every push. The tests
only use small programs of this project, so other programs can still behave
differently.

## What each backend uses

| | Processes | Regions | Reading | Writing | Protection |
|---|---|---|---|---|---|
| Windows | Tool Help snapshot | `VirtualQueryEx` | `ReadProcessMemory` | `WriteProcessMemory` | `VirtualProtectEx` |
| Linux, Android | `/proc` | `/proc/<pid>/maps` | `process_vm_readv` | `process_vm_writev` | unsupported |
| macOS | `libproc` | `mach_vm_region` | `mach_vm_read_overwrite` | `mach_vm_write` | `mach_vm_protect` |

To see what the backend reports on your machine:

```sh
cargo run -p memforge-platform --example inspect           # capabilities and processes
cargo run -p memforge-platform --example inspect -- <PID>  # regions of one process
```

## Windows

- Attaching asks for the right to query, read and wait for the process, and
  nothing else. The rights to write or to change a protection are only
  requested when needed. Processes of other users usually require an elevated
  MemForge, and protected processes refuse access even then.
- `ReadProcessMemory` fails for a whole range if one page is inaccessible. The
  backend then reads page by page up to that point.
- `WriteProcessMemory` would make read-only pages writable by itself. The backend
  only passes it memory that is writable already.
- A 32-bit process also contains 64-bit system code above 4 GiB. Those regions
  are listed, although the program's own pointers cannot reach them.
- Whether an image region is shared is reported as unknown, because one image
  can mix shared and copy-on-write sections.
- On Windows 10 for ARM64 the architecture of an emulated x86_64 process cannot
  be told apart from a native one and is reported as unknown.

## Linux

- Listing regions and reading memory go through the kernel's ptrace check, and
  reading is stricter. Attaching tests both, so a refusal shows up at once.
- With Yama's `ptrace_scope` set to 1, a process may only read its descendants
  unless it is root or has `CAP_SYS_PTRACE`. The error message and the
  capability report name the setting that is in effect.
- `/proc` may be missing, which is reported as an unsupported capability. With
  `hidepid`, processes of other users are absent from the list.
- Kernel threads have no memory of their own and cannot be attached to.
- User names come from `/etc/passwd`. Accounts from a directory service appear
  as a number.
- The protection of another process cannot be changed. `mprotect` only works on
  the calling process.
- x32 programs are reported with an unknown architecture.

## macOS

The integration tests pass as root on the Macs of GitHub. Without root, and with
programs that were not written for the tests, nothing has been tried.

- Regions and reading need the target's task port. macOS gives it to root and to
  programs with a debugger entitlement. System Integrity Protection and the
  hardened runtime block many targets regardless.
- The owner and start time of other users' processes are only visible to root.
- Allocators set aside many gigabytes that are never used. Private regions of 16 MiB or
  more without any storage are listed as reserved and are not searched.
- The architecture is read from the program file. For a universal binary it is
  unknown which part is running, so it is reported as unknown.

## Android

The Linux backend compiles for Android. App sandboxing and SELinux limit an
ordinary app to its own processes, so little more than process metadata is to be
expected. It needs a device or an emulator to be tested.

## BSD

There is no backend yet. [ADR 0004](adr/0004-no-bsd-backend-yet.md) explains why
and what would change that.

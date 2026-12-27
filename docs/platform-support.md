# Platform support

## Status

No backend is implemented yet, so **no platform is supported**. A platform is
listed as supported only after its backend has passed its tests there.

| Platform | Backend | Tested |
|---|---|---|
| Windows 10 and 11 | planned, phase 3 | no |
| Linux | planned, phase 3 | no |
| macOS | planned, phase 3 | no |
| FreeBSD, OpenBSD, NetBSD | to be researched, phase 3 | no |
| Android | to be researched, phase 3 | no |

## Feasibility

These are research notes to plan the backends. They have not been confirmed by
running code, and each one has to be checked against the OS documentation when
its backend is written.

| | Processes | Regions | Reading |
|---|---|---|---|
| Windows | Tool Help snapshot | `VirtualQueryEx` | `ReadProcessMemory` |
| Linux | `/proc` | `/proc/<pid>/maps` | `process_vm_readv` |
| macOS | `libproc` | `mach_vm_region` | `mach_vm_read_overwrite` |
| FreeBSD | `sysctl` | `sysctl` (`KERN_PROC_VMMAP`) | `ptrace` (`PT_IO`) |
| OpenBSD | `sysctl` | `sysctl`, heavily restricted | `ptrace` (`PT_IO`), restricted |
| NetBSD | `sysctl` | `sysctl` | `ptrace` (`PT_IO`) |
| Android | `/proc`, mostly own processes | `/proc/<pid>/maps` | `process_vm_readv` |

### Windows

- Listing regions needs `PROCESS_QUERY_INFORMATION`, reading needs
  `PROCESS_VM_READ`. Processes of other users usually require an elevated
  MemForge, and protected processes refuse access even then.
- A range is only read if all of it is accessible, so a failed read has to be
  retried in smaller pieces.
- 32-bit processes run under WOW64 and have to be reported as such.

### Linux

- Reading is subject to the kernel's ptrace access check. With Yama's
  `ptrace_scope` set to 1, the default on several distributions, a process may
  only read its descendants unless it has `CAP_SYS_PTRACE`.
- `/proc` may be missing or mounted with `hidepid`, which hides the processes
  of other users.
- Containers may filter `process_vm_readv` with seccomp.

### macOS

- Both regions and reading need the target's task port from `task_for_pid`.
  That requires root or a debugger entitlement, and System Integrity Protection
  and the hardened runtime block many targets regardless.
- Memory pages are 16 KiB on Apple Silicon.

### BSD

- The three systems differ and are evaluated one by one.
- `PT_IO` needs the target to be attached and stopped. That conflicts with
  observing a running process, so it needs a decision before it is used.

### Android

- App sandboxing and SELinux limit an ordinary app to its own processes. The
  first goal is process metadata, not reading other apps.

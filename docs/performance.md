# Performance

All numbers come from one machine: Windows 11, AMD Ryzen 5 4500 with 6 cores and
12 threads. Linux, macOS and other processors have not been measured.

| Subject | Where |
|---|---|
| Pattern algorithms, chunk sizes, one thread and many, peak memory | [ADR 0005](adr/0005-scanner-algorithms.md) |
| Snapshot formats, writing, verifying and comparing | [ADR 0006](adr/0006-snapshot-format.md) |
| CPU use, a large program, writing, freezing, allocations and pointer scans | below |

## CPU use

The release build of `memforge scan` on another process with 2 GiB of random
data, limited to three threads with `RAYON_NUM_THREADS=3`, at low priority.
Median of three runs, for the whole program including its start:

| Scan | Time | CPU time | Threads busy | Peak memory |
|---|---|---|---|---|
| `i32` equal | 481 ms | 1203 ms | 2.4 | 9 MiB |
| `f32` between | 855 ms | 2156 ms | 2.5 | 9 MiB |
| Pattern with wildcards | 356 ms | 766 ms | 2.1 | 9 MiB |

By default a scan uses every processor. Set `RAYON_NUM_THREADS` to a smaller
number to keep the computer responsive.

## A large program

A Python program with 6 million small objects, which has 2.7 GiB of memory in 2700
writable regions. Single runs of the release build with three threads at low
priority, for the whole program including its start:

| Operation | Time | CPU time | Peak memory |
|---|---|---|---|
| `i32` equal | 0.6 s | 1.5 s | 9 MiB |
| `f32` with a tolerance | 0.6 s | 1.6 s | 9 MiB |
| Pattern with wildcards | 0.4 s | 0.9 s | 9 MiB |
| `i32` equal to 0, stops at 10 million results and saves them | 1.4 s | 1.4 s | 186 MiB |
| Loading these and scanning them again | 1.9 s | 1.9 s | 287 MiB |
| Pointer scan with 145 million pointers | 6.4 s | 14.6 s | at least 1.9 GiB |

The pointer scan needed `--max-pointers`, because this is more than the usual limit
of 50 million. Its list alone takes up 2.2 GiB.

## Writing

One write to a process, here MemForge itself:

| Size | Only the system call | With all checks |
|---|---|---|
| 4 bytes | 7.7 µs | 0.6 ms |
| 4 KiB | 8.4 µs | 0.6 ms |
| 1 MiB | 61 µs | 1.5 ms |

The checks list the memory regions, read the old value and read the result back.
Listing the regions takes most of that time, and more of it in a program with many
regions.

## Freezing

Processor time of `memforge memory freeze` in 10 seconds, after it had started.
Windows counts it in steps of 16 ms:

| Values | Interval | CPU time |
|---|---|---|
| 1 | 100 ms | less than 16 ms |
| 100 | 100 ms | less than 16 ms |
| 1 | 10 ms | 16 ms |
| 100 | 10 ms | 234 ms |

The process did not change the values, so this is the cost of looking at them.

## Allocations

Number of allocations of a first scan in chunks of 64 KiB, with three threads:

| Memory | No matches | Unknown value |
|---|---|---|
| 16 MiB | 586 | 1105 |
| 64 MiB | 2252 | 4308 |
| 256 MiB | 8911 | 17114 |

That is about two allocations per chunk, or four for an unknown value. The count
grows with the memory being scanned, although the peak memory of a scan without
matches does not. Whether fewer allocations would make scans faster has not been
tested.

## Pointer scans

64 MiB of memory with 2 million pointers to random places, offsets up to 256
bytes and three threads. Reading costs nothing here, so this is the speed of the
search itself:

| Depth | Time |
|---|---|
| 1 | 59 ms |
| 5 | 73 ms |

A real program has other patterns of pointers, and large ones have not been
measured.

## Repeating the measurements

```sh
cargo bench -p memforge-scanner
cargo bench -p memforge-scanner --bench allocations
cargo bench -p memforge-snapshot
cargo bench -p memforge-pointer
cargo bench -p memforge-integration-tests
```

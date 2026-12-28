# Performance

All numbers come from one machine: Windows 11, AMD Ryzen 5 4500 with 6 cores and
12 threads. Linux, macOS and other processors have not been measured.

| Subject | Where |
|---|---|
| Pattern algorithms, chunk sizes, one thread and many, peak memory | [ADR 0005](adr/0005-scanner-algorithms.md) |
| Snapshot formats, writing, verifying and comparing | [ADR 0006](adr/0006-snapshot-format.md) |
| CPU use, allocations and pointer scans | below |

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

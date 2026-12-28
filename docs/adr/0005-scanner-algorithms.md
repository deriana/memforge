# 0005: Pattern search, chunk size and candidate storage

Status: accepted, 2026-12-28

## Context

The PRD asks to choose scanning algorithms by measurement. It names
Boyer-Moore-Horspool, SIMD-assisted matching and testing every offset as
options for byte patterns. It also requires large scans to use bounded memory.

All numbers below come from one machine: Windows 11, AMD Ryzen 5 4500 with 6
cores and 12 threads. They can be repeated with

```sh
cargo bench -p memforge-scanner
cargo bench -p memforge-integration-tests
```

## Pattern search

One thread, 8 MiB of memory, in GiB/s:

| Pattern | Data | Every offset | Horspool | `memchr` anchor |
|---|---|---|---|---|
| `48 8B ?? ?? 89 45` | program file | 0.82 | 0.59 | **2.21** |
| `DE AD BE EF 12 34 56 78` | program file | 1.27 | 2.62 | **22.1** |
| `00 00 00 01` | program file | 0.66 | 0.82 | **3.72** |
| `48 8B ?? ?? 89 45` | half zeros | 1.00 | 0.62 | **3.98** |
| `DE AD BE EF 12 34 56 78` | half zeros | 1.27 | 2.65 | **22.0** |
| `00 00 00 01` | half zeros | 0.57 | 0.42 | **6.28** |

**Decision:** look for one known byte of the pattern with `memchr`, which uses
SIMD, and test the whole pattern where it occurs. The first known byte that is
not zero serves as the anchor, because zero is the most common byte in memory. A
pattern without any fully known byte falls back to testing every offset.

Horspool can only skip up to the last wildcard, and signatures of program code
usually have some. It was even slower than testing every offset there.

## Chunk size

Scan for an `i32` through `ReadProcessMemory`, 256 MiB, in GiB/s:

| Threads | 16 KiB | 64 KiB | 256 KiB | 1 MiB | 4 MiB |
|---|---|---|---|---|---|
| 1 | 2.44 | 2.67 | **2.78** | 2.37 | 2.45 |
| 12 | 7.30 | **8.90** | 7.36 | 5.66 | 3.56 |

**Decision:** 64 KiB. The likely reasons are that large chunks no longer fit the
processor caches and that small ones spend more time in system calls. The caller can choose a different size.

This is a compromise. A separate comparison alternated between two sizes, 25
runs each with 12 threads on 256 MiB. Median time in milliseconds:

| Scan for an `i32` | 64 KiB | 256 KiB |
|---|---|---|
| Exact value | **29.8** | 35.5 |
| Unknown value, first scan | 88.9 | **65.3** |
| Unknown value, next scan | 198.7 | **170.9** |

Scans for a known value are expected to be more common, so they decide the
default. Scans for an unknown value may deserve their own size later.

## Candidate storage

A list needs 8 bytes for each address in addition to the value. After a scan for
an unknown 32-bit value every fourth address is a candidate, so a list would
take three times the memory being scanned. Cutting the list off at a limit
would silently lose the value being looked for.

**Decision:** such a scan keeps a copy of the memory and one bit per address.
As soon as a list would be smaller, the candidates are turned into one. The copy
is limited to 1 GiB by default, and a scan that would exceed the limit is
refused before it starts.

## Memory use

Measured with a synthetic process of 8 GiB and the default options:

| Scan | Peak memory |
|---|---|
| No matches | 9 MiB |
| Every byte matches, stopped at the limit of 10 million | 181 MiB |

A scan for an unknown value needs a little more than the size of the selected
regions, and the scan after it up to twice that.

## Consequences

- `memchr` and `rayon` are dependencies of the scanner. Both are widely used,
  maintained and licensed under MIT, with alternatives, and need no platform
  support beyond the standard library.
- Typed scans use a plain loop. It reached 8.9 GiB/s with 12 threads, reading
  included, which is enough for interactive use. SIMD code was not tried.
- Linux and other processors have not been measured. The chunk size should be
  checked there before the first release.

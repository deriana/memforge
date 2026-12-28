# 0006: Snapshot format

Status: accepted, 2026-12-28

## Context

The PRD asks for a versioned binary format with bounded memory use, optional
compression and detection of damage. CBOR, MessagePack and a custom format were
to be evaluated.

A snapshot is a little metadata and a lot of raw memory. The formats were
compared on 64 MiB of memory in pieces of 256 KiB, on the machine described in
[ADR 0005](0005-scanner-algorithms.md):

| Format | Write | Read | Added size |
|---|---|---|---|
| CBOR (`ciborium`) | 8.1 GiB/s | 9.8 GiB/s | 6140 bytes |
| MessagePack (`rmp-serde`) | 8.2 GiB/s | 9.8 GiB/s | 2812 bytes |
| Custom | 8.0 GiB/s | 21.8 GiB/s | 3328 bytes |
| SHA-256 alone | 1.9 GiB/s | | |

Every format is faster than the hash that has to run over all of it, and none
adds a relevant amount of data. Speed and size do not decide the matter.

## Decision

**A custom format**, described in [snapshot-format.md](../snapshot-format.md).
Files may come from someone else. With a format this small, every length is
checked in one place before it is used, and a file can be read piece by piece
without a general parser in between. The cost is that other programs need the
description to read a file.

**SHA-256** at the end of the file detects damage. BLAKE3 would be faster, but
its crate needs a C compiler on some targets. The hash gives no secrecy and does
not prove who wrote the file, because anyone can compute it.

**LZ4** compression, on by default, in pure Rust. Each piece is compressed by
itself, and kept as it is if that is smaller. Measured with
`cargo bench -p memforge-snapshot`, half program file and half zeros:

| | Size | Capture | Verify | Compare |
|---|---|---|---|---|
| Not compressed | 100 % | 1.29 GiB/s | 1.75 GiB/s | 0.84 GiB/s |
| LZ4 | 27 % | 0.95 GiB/s | 2.99 GiB/s | 1.37 GiB/s |

Capturing is slower, but everything after it is faster because less is hashed.

## Consequences

- Writing, reading and comparing use a few buffers of at most 1 MiB, plus the
  metadata, whatever the size of the snapshot.
- Because the hash comes last, contents are only known to be intact after the
  whole file was read. Results are therefore not reported before that.
- The process is not paused, so parts of a snapshot are captured moments apart.
- `sha2`, `lz4_flex` and `tempfile` are new dependencies. All three are
  maintained and licensed under MIT, or MIT and Apache 2.0.

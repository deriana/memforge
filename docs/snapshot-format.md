# Snapshot format, version 1

A snapshot file (`.mfsnap`) holds copies of memory regions of one process. It is
not encrypted. [ADR 0006](adr/0006-snapshot-format.md) explains the choices.

All numbers are little-endian and unsigned. A *text* is its length in bytes as
`u32`, followed by UTF-8. An *optional* value is a byte 0 for nothing, or a byte
1 followed by the value.

## File

| Field | Size | Contents |
|---|---|---|
| Magic | 8 | `MFSNAP\r\n` |
| Version | 4 | 1 |
| Metadata length | 4 | At most 64 MiB |
| Metadata | as given | See below |
| Pieces of memory | any number | See below |
| End | 1 | 0 |
| Integrity hash | 32 | SHA-256 of everything before it |

Nothing follows the hash.

## Metadata

| Field | Type |
|---|---|
| Start of the capture, in seconds since 1970 | `u64` |
| Process id | `u32` |
| Process name | text |
| Path of the program | optional text |
| Architecture: 0 unknown, 1 x86, 2 x86_64, 3 arm, 4 arm64, 5 riscv64 | `u8` |
| Start time of the process, in units of the platform | optional `u64` |
| Operating system | text |
| Byte order of the memory: 0 little-endian, 1 big-endian | `u8` |
| Number of regions | `u64` |
| Regions, in ascending order without overlaps | see below |

Each region:

| Field | Type |
|---|---|
| Start address | `u64` |
| Size, not zero | `u64` |
| State: 0 committed, 1 reserved | `u8` |
| Type: 0 unknown, 1 anonymous, 2 mapped, 3 image | `u8` |
| Flags, from the lowest bit: read, write, execute, guarded, sharing is known, shared | `u8` |
| Backing file | optional text |
| Label | optional text |

## Pieces of memory

| Field | Type |
|---|---|
| Kind: 1 as it is, 2 compressed as an LZ4 block | `u8` |
| Address | `u64` |
| Size in memory, from 1 byte to 1 MiB | `u32` |
| Size in the file | `u32` |
| Data | as given |

Pieces are in ascending order, do not overlap and lie within one region each.
Memory of a region that no piece covers could not be read.

## Compatibility

- Any change to the format raises the version.
- MemForge reads every version up to its own. It refuses later ones with a
  message that names both versions.
- A test holds a version 1 file that is built by hand from this document.

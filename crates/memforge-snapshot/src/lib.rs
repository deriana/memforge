//! Snapshot files of process memory.
//!
//! [`capture`] copies regions of a process into a file, [`SnapshotReader`]
//! reads it back and [`compare`] finds the differences between two of them.
//! All of them stream, so a snapshot may be larger than the available memory.
//!
//! A snapshot holds raw process memory, which can include passwords and keys.
//! The hash inside detects damage. It neither hides the contents nor proves who
//! wrote them.

#![forbid(unsafe_code)]

mod capture;
mod codec;
mod compare;
mod file;
mod memory;
mod metadata;
mod reader;

pub use capture::{CaptureOptions, CaptureSummary, capture};
pub use compare::{Change, CompareOptions, SnapshotComparison, compare};
pub use file::{open_snapshot, write_private_file};
pub use memory::SnapshotMemory;
pub use metadata::{FORMAT_VERSION, SnapshotMetadata};
pub use reader::{Chunk, IntegrityHash, SnapshotInfo, SnapshotReader, extract};

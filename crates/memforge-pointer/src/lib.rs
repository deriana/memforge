//! Finds pointer paths to an address and follows them later.
//!
//! The address of a value usually differs each time a program runs. A path from
//! a module of the program to the value, such as `game.exe+0x1a40,0x10,0x8`,
//! often stays the same. [`scan`] finds such paths and [`check`] follows them
//! again, also in another run of the program or in a snapshot.

#![forbid(unsafe_code)]

mod index;
mod layout;
mod path;
mod search;

pub use layout::{Broken, Layout, Resolution, check, targets};
pub use path::{Base, PointerPath, read_paths, write_paths};
pub use search::{MAX_DEPTH, MAX_OFFSET, PointerScan, PointerScanOptions, scan};

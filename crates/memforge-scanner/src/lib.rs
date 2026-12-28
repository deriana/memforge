//! Typed and pattern scans over the memory of a process.
//!
//! [`ScanSession`] looks for typed values and narrows the results down over
//! several scans. [`find_patterns`] looks for byte patterns once. Both reach the
//! process only through [`memforge_core::ProcessMemory`].

#![forbid(unsafe_code)]

mod comparison;
mod engine;
mod find;
mod pattern;
mod results;
mod session;
mod value;

pub use comparison::Comparison;
pub use engine::{ScanOptions, ScanStatistics};
pub use find::{PatternMatch, PatternScan, find_patterns};
pub use pattern::Pattern;
pub use session::{ScanQuery, ScanResult, ScanSession};
pub use value::{MemoryDataType, Value};

//! Typed and pattern scans over the memory of a process.
//!
//! [`ScanSession`] looks for typed values and narrows the results down over
//! several scans. [`find_patterns`] looks for byte patterns once. Both reach the
//! process only through [`memforge_core::ProcessMemory`].

#![forbid(unsafe_code)]

mod comparison;
mod engine;
mod file;
mod find;
mod pattern;
mod results;
mod scalar;
mod session;

pub use comparison::Comparison;
pub use engine::{ScanOptions, ScanStatistics};
pub use file::{read_results, write_results};
pub use find::{PatternMatch, PatternScan, find_patterns};
pub use memforge_core::{MemoryDataType, Value};
pub use pattern::Pattern;
pub use session::{ScanQuery, ScanResult, ScanSession};

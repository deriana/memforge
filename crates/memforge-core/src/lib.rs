//! Platform-agnostic memory inspection engine.
//!
//! This crate knows nothing about any operating system. It defines the traits
//! a platform backend implements and builds everything else on top of them.

#![forbid(unsafe_code)]

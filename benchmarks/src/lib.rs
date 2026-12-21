//! Benchmark subjects that are not already part of an examples crate.
//!
//! Every function here is unit-tested, so a benchmark never compares two
//! implementations that disagree.

pub mod false_sharing;
pub mod layout;
pub mod strings;

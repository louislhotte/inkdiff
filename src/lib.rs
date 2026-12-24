#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

mod cleanup;
mod diff;
mod myers;
mod script;
mod tokens;

pub use diff::{Diff, diff, diff_minimal};

//! A high-performance text diffing engine.
//!
//! ```
//! use inkdiff::{Diff, diff};
//!
//! assert_eq!(
//!     diff("the cat sat", "the dog sat"),
//!     [
//!         Diff::Equal("the "),
//!         Diff::Delete("cat"),
//!         Diff::Insert("dog"),
//!         Diff::Equal(" sat"),
//!     ],
//! );
//! ```

mod diff;
mod myers;

pub use diff::{Diff, diff};

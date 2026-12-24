//! An edit script: the runs of a diff by kind and length, without their text.
//!
//! Lengths are in bytes. The text of a run is found by walking the script
//! along both inputs: an `Equal` run advances in both, a `Delete` in the old
//! input only and an `Insert` in the new input only.

use crate::myers::Op;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Edit {
    pub(crate) op: Op,
    pub(crate) len: usize,
}

/// Collects runs pushed in order into a script in which no run is empty,
/// consecutive runs differ in kind, and a deletion comes before the insertion
/// that replaces it.
#[derive(Default)]
pub(crate) struct Builder {
    edits: Vec<Edit>,
    /// Bytes deleted and inserted since the last `Equal` run.
    deleted: usize,
    inserted: usize,
}

impl Builder {
    pub(crate) fn push(&mut self, op: Op, len: usize) {
        if len == 0 {
            return;
        }
        match op {
            Op::Delete => self.deleted += len,
            Op::Insert => self.inserted += len,
            Op::Equal => {
                self.flush();
                match self.edits.last_mut() {
                    Some(Edit {
                        op: Op::Equal,
                        len: last,
                    }) => *last += len,
                    _ => self.edits.push(Edit { op, len }),
                }
            }
        }
    }

    fn flush(&mut self) {
        if self.deleted > 0 {
            self.edits.push(Edit {
                op: Op::Delete,
                len: self.deleted,
            });
            self.deleted = 0;
        }
        if self.inserted > 0 {
            self.edits.push(Edit {
                op: Op::Insert,
                len: self.inserted,
            });
            self.inserted = 0;
        }
    }

    pub(crate) fn finish(mut self) -> Vec<Edit> {
        self.flush();
        self.edits
    }
}

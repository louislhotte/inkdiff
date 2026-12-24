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

#[cfg(test)]
mod tests {
    use super::*;
    use Op::{Delete, Equal, Insert};

    fn built(runs: &[(Op, usize)]) -> Vec<(Op, usize)> {
        let mut builder = Builder::default();
        for &(op, len) in runs {
            builder.push(op, len);
        }
        builder
            .finish()
            .iter()
            .map(|edit| (edit.op, edit.len))
            .collect()
    }

    #[test]
    fn consecutive_runs_of_one_kind_are_merged() {
        assert_eq!(built(&[(Equal, 1), (Equal, 2)]), [(Equal, 3)]);
        assert_eq!(built(&[(Delete, 1), (Delete, 2)]), [(Delete, 3)]);
        assert_eq!(built(&[(Insert, 1), (Insert, 2)]), [(Insert, 3)]);
    }

    #[test]
    fn a_deletion_comes_before_the_insertion_that_replaces_it() {
        assert_eq!(
            built(&[(Insert, 2), (Delete, 3)]),
            [(Delete, 3), (Insert, 2)]
        );
        // However the runs of one change are interleaved.
        assert_eq!(
            built(&[
                (Equal, 1),
                (Insert, 1),
                (Delete, 2),
                (Insert, 4),
                (Delete, 8),
                (Equal, 1)
            ]),
            [(Equal, 1), (Delete, 10), (Insert, 5), (Equal, 1)],
        );
    }

    #[test]
    fn empty_runs_are_dropped() {
        assert_eq!(built(&[]), []);
        assert_eq!(built(&[(Equal, 0), (Delete, 0), (Insert, 0)]), []);
        // An empty equality does not separate two changes.
        assert_eq!(
            built(&[(Delete, 1), (Equal, 0), (Delete, 1)]),
            [(Delete, 2)]
        );
        // An empty change does not separate two equalities.
        assert_eq!(built(&[(Equal, 1), (Insert, 0), (Equal, 1)]), [(Equal, 2)]);
    }

    #[test]
    fn a_change_at_the_end_is_not_lost() {
        assert_eq!(built(&[(Equal, 1), (Insert, 2)]), [(Equal, 1), (Insert, 2)]);
        assert_eq!(built(&[(Delete, 2)]), [(Delete, 2)]);
    }
}

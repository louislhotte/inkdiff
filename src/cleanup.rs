//! Passes that rewrite an edit script into an equivalent, tidier one.

use crate::diff::{split_common_prefix, split_common_suffix};
use crate::myers::Op;
use crate::script::{Builder, Edit};

/// Reorders and merges edits without changing what the script does, as
/// diff-match-patch's `diff_cleanupMerge`:
///
/// - text that a deletion and the insertion replacing it start or end with in
///   common becomes part of the neighbouring equality;
/// - an edit between two equalities that can slide over one of them does, so
///   `A<ins>BA</ins>C` becomes `<ins>AB</ins>AC`, which removes an equality.
pub(crate) fn merge(edits: &mut Vec<Edit>, old: &str, new: &str) {
    loop {
        factor_common_affixes(edits, old, new);
        if !slide_edits(edits, old, new) {
            break;
        }
    }
}

/// Moves the common prefix and suffix of each deletion and its insertion into
/// the equalities around them, and merges consecutive edits of one kind.
fn factor_common_affixes(edits: &mut Vec<Edit>, old: &str, new: &str) {
    let mut builder = Builder::default();
    let (mut old_at, mut new_at) = (0, 0);
    let mut runs = edits.iter().peekable();
    while let Some(edit) = runs.next() {
        if edit.op == Op::Equal {
            builder.push(Op::Equal, edit.len);
            old_at += edit.len;
            new_at += edit.len;
            continue;
        }
        // Everything deleted and inserted up to the next equality.
        let (mut deleted, mut inserted) = (0, 0);
        let mut change = Some(edit);
        while let Some(edit) = change {
            match edit.op {
                Op::Delete => deleted += edit.len,
                _ => inserted += edit.len,
            }
            change = runs.next_if(|next| next.op != Op::Equal);
        }
        let (prefix, deletion, insertion) = split_common_prefix(
            &old[old_at..old_at + deleted],
            &new[new_at..new_at + inserted],
        );
        let (deletion, insertion, suffix) = split_common_suffix(deletion, insertion);
        builder.push(Op::Equal, prefix.len());
        builder.push(Op::Delete, deletion.len());
        builder.push(Op::Insert, insertion.len());
        builder.push(Op::Equal, suffix.len());
        old_at += deleted;
        new_at += inserted;
    }
    *edits = builder.finish();
}

/// Slides each edit that sits alone between two equalities over one of them
/// when the text allows it. Returns whether anything moved; the script may
/// then hold consecutive edits of one kind.
fn slide_edits(edits: &mut Vec<Edit>, old: &str, new: &str) -> bool {
    let mut moved = false;
    let mut out: Vec<Edit> = Vec::with_capacity(edits.len());
    let (mut old_at, mut new_at) = (0, 0);
    let mut i = 0;
    while i < edits.len() {
        let Edit { op, len } = edits[i];
        i += 1;
        if op == Op::Equal {
            out.push(Edit { op, len });
            old_at += len;
            new_at += len;
            continue;
        }
        // The side the edit's text is on, and where the edit starts in it.
        let (text, at) = if op == Op::Delete {
            (old, &mut old_at)
        } else {
            (new, &mut new_at)
        };
        let before = match out.last() {
            Some(Edit { op: Op::Equal, len }) => *len,
            _ => 0,
        };
        let after = match edits.get(i) {
            Some(Edit { op: Op::Equal, len }) => *len,
            _ => 0,
        };
        let edit = &text[*at..*at + len];
        if before == 0 || after == 0 {
            // Not alone between two equalities.
            *at += len;
        } else if edit.ends_with(&text[*at - before..*at]) {
            // Slide left: the equality before becomes part of the one after.
            out.pop();
            edits[i].len += before;
            old_at -= before;
            new_at -= before;
            *(if op == Op::Delete {
                &mut old_at
            } else {
                &mut new_at
            }) += len;
            moved = true;
        } else if edit.starts_with(&text[*at + len..*at + len + after]) {
            // Slide right: the equality after becomes part of the one before.
            out.last_mut().expect("there is an equality before").len += after;
            i += 1;
            old_at += after;
            new_at += after;
            *(if op == Op::Delete {
                &mut old_at
            } else {
                &mut new_at
            }) += len;
            moved = true;
        } else {
            *at += len;
        }
        out.push(Edit { op, len });
    }
    *edits = out;
    moved
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use Op::{Delete, Equal, Insert};

    /// Runs `pass` on a diff written out with its text, and returns the
    /// result the same way.
    pub(crate) fn rewrite(
        diff: &[(Op, &str)],
        pass: fn(&mut Vec<Edit>, &str, &str),
    ) -> Vec<(Op, String)> {
        let (mut old, mut new) = (String::new(), String::new());
        let mut edits = Vec::new();
        for &(op, text) in diff {
            if op != Insert {
                old.push_str(text);
            }
            if op != Delete {
                new.push_str(text);
            }
            if !text.is_empty() {
                edits.push(Edit {
                    op,
                    len: text.len(),
                });
            }
        }
        pass(&mut edits, &old, &new);

        let (mut old_at, mut new_at) = (0, 0);
        edits
            .iter()
            .map(|edit| {
                let text = match edit.op {
                    Insert => &new[new_at..new_at + edit.len],
                    _ => &old[old_at..old_at + edit.len],
                };
                if edit.op != Insert {
                    old_at += edit.len;
                }
                if edit.op != Delete {
                    new_at += edit.len;
                }
                (edit.op, text.to_string())
            })
            .collect()
    }

    fn merged(diff: &[(Op, &str)]) -> Vec<(Op, String)> {
        rewrite(diff, merge)
    }

    fn owned(diff: &[(Op, &str)]) -> Vec<(Op, String)> {
        diff.iter()
            .map(|&(op, text)| (op, text.to_string()))
            .collect()
    }

    // The cases of diff-match-patch's testDiffCleanupMerge.

    #[test]
    fn merge_leaves_a_tidy_diff_alone() {
        assert_eq!(merged(&[]), []);
        let diff = [(Equal, "a"), (Delete, "b"), (Insert, "c")];
        assert_eq!(merged(&diff), owned(&diff));
    }

    #[test]
    fn merge_joins_consecutive_edits_of_one_kind() {
        assert_eq!(
            merged(&[(Equal, "a"), (Equal, "b"), (Equal, "c")]),
            owned(&[(Equal, "abc")])
        );
        assert_eq!(
            merged(&[(Delete, "a"), (Delete, "b"), (Delete, "c")]),
            owned(&[(Delete, "abc")])
        );
        assert_eq!(
            merged(&[(Insert, "a"), (Insert, "b"), (Insert, "c")]),
            owned(&[(Insert, "abc")])
        );
        assert_eq!(
            merged(&[
                (Delete, "a"),
                (Insert, "b"),
                (Delete, "c"),
                (Insert, "d"),
                (Equal, "e"),
                (Equal, "f")
            ]),
            owned(&[(Delete, "ac"), (Insert, "bd"), (Equal, "ef")]),
        );
    }

    #[test]
    fn merge_factors_out_common_prefixes_and_suffixes() {
        assert_eq!(
            merged(&[(Delete, "a"), (Insert, "abc"), (Delete, "dc")]),
            owned(&[(Equal, "a"), (Delete, "d"), (Insert, "b"), (Equal, "c")]),
        );
        assert_eq!(
            merged(&[
                (Equal, "x"),
                (Delete, "a"),
                (Insert, "abc"),
                (Delete, "dc"),
                (Equal, "y")
            ]),
            owned(&[(Equal, "xa"), (Delete, "d"), (Insert, "b"), (Equal, "cy")]),
        );
    }

    #[test]
    fn merge_slides_edits_over_equalities() {
        assert_eq!(
            merged(&[(Equal, "a"), (Insert, "ba"), (Equal, "c")]),
            owned(&[(Insert, "ab"), (Equal, "ac")]),
        );
        assert_eq!(
            merged(&[(Equal, "c"), (Insert, "ab"), (Equal, "a")]),
            owned(&[(Equal, "ca"), (Insert, "ba")]),
        );
        assert_eq!(
            merged(&[
                (Equal, "a"),
                (Delete, "b"),
                (Equal, "c"),
                (Delete, "ac"),
                (Equal, "x")
            ]),
            owned(&[(Delete, "abc"), (Equal, "acx")]),
        );
        assert_eq!(
            merged(&[
                (Equal, "x"),
                (Delete, "ca"),
                (Equal, "c"),
                (Delete, "b"),
                (Equal, "a")
            ]),
            owned(&[(Equal, "xca"), (Delete, "cba")]),
        );
    }

    #[test]
    fn merge_handles_empty_results_and_empty_edits() {
        assert_eq!(
            merged(&[(Delete, "b"), (Insert, "ab"), (Equal, "c")]),
            owned(&[(Insert, "a"), (Equal, "bc")]),
        );
        assert_eq!(
            merged(&[(Equal, ""), (Insert, "a"), (Equal, "b")]),
            owned(&[(Insert, "a"), (Equal, "b")])
        );
    }

    #[test]
    fn merge_never_splits_a_char() {
        // 'é' and 'è' share their first byte, '€' and 'Ƭ' their last.
        let diff = [(Delete, "é€"), (Insert, "èƬ")];
        assert_eq!(merged(&diff), owned(&diff));
    }
}

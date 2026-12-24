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
    if is_factored(edits, old, new) {
        return;
    }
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

/// Whether `edits` is as [`factor_common_affixes`] would leave it, which most
/// scripts are: no two consecutive edits of one kind, no insertion before its
/// deletion, and no deletion that starts or ends with the same char as its
/// insertion.
fn is_factored(edits: &[Edit], old: &str, new: &str) -> bool {
    let (mut old_at, mut new_at) = (0, 0);
    for (edit, next) in edits
        .iter()
        .zip(edits.iter().skip(1).map(Some).chain([None]))
    {
        match (edit.op, next.map(|next| next.op)) {
            (Op::Equal, Some(Op::Equal))
            | (Op::Delete, Some(Op::Delete))
            | (Op::Insert, Some(Op::Insert | Op::Delete)) => return false,
            (Op::Delete, Some(Op::Insert)) => {
                let deletion = &old[old_at..old_at + edit.len];
                let insertion = &new[new_at..new_at + next.map_or(0, |next| next.len)];
                if deletion.chars().next() == insertion.chars().next()
                    || deletion.chars().next_back() == insertion.chars().next_back()
                {
                    return false;
                }
            }
            _ => {}
        }
        if edit.op != Op::Insert {
            old_at += edit.len;
        }
        if edit.op != Op::Delete {
            new_at += edit.len;
        }
    }
    true
}

/// Whether some edit sits alone between two equalities. Only such an edit
/// can slide.
fn has_lone_edit(edits: &[Edit]) -> bool {
    edits
        .windows(3)
        .any(|run| run[0].op == Op::Equal && run[1].op != Op::Equal && run[2].op == Op::Equal)
}

/// Slides each edit that sits alone between two equalities over one of them
/// when the text allows it. Returns whether anything moved; the script may
/// then hold consecutive edits of one kind.
fn slide_edits(edits: &mut Vec<Edit>, old: &str, new: &str) -> bool {
    if !has_lone_edit(edits) {
        return false;
    }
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

/// Trades minimality for readability, as diff-match-patch's
/// `diff_cleanupSemantic`:
///
/// - an equality no longer than the changes on both sides of it is coincidental
///   and becomes part of one larger change;
/// - an edit that can slide sideways is put where it lines up best with word
///   and line boundaries;
/// - a deletion whose end is the start of its insertion, or the reverse, keeps
///   that overlap as an equality when it is at least half of either.
pub(crate) fn semantic(edits: &mut Vec<Edit>, old: &str, new: &str) {
    if eliminate_coincidental_equalities(edits, old, new) {
        merge(edits, old, new);
    }
    align_edits_to_boundaries(edits, old, new);
    split_overlaps(edits, old, new);
    // Splitting an overlap can leave an edit free to slide, or a deletion and
    // its insertion with a common end.
    merge(edits, old, new);
}

/// Replaces each equality that is no longer than the changes before and after
/// it by a deletion and an insertion of its text. Returns whether any was.
fn eliminate_coincidental_equalities(edits: &mut Vec<Edit>, old: &str, new: &str) -> bool {
    // Only an equality with a change on each side can be coincidental.
    let between_changes =
        |run: &[Edit]| run[0].op != Op::Equal && run[1].op == Op::Equal && run[2].op != Op::Equal;
    if !edits.windows(3).any(between_changes) {
        return false;
    }
    let stretches: Vec<(bool, usize, usize)> = edits
        .iter()
        .map(|edit| match edit.op {
            Op::Equal => (true, edit.len, edit.len),
            Op::Delete => (false, edit.len, 0),
            Op::Insert => (false, 0, edit.len),
        })
        .collect();
    let spans = spans(&stretches, old, new);
    let coincidental = coincidental_equalities(&spans);
    if !coincidental.contains(&true) {
        return false;
    }
    let mut builder = Builder::default();
    for (edit, &coincidental) in edits.iter().zip(&coincidental) {
        if coincidental {
            builder.push(Op::Delete, edit.len);
            builder.push(Op::Insert, edit.len);
        } else {
            builder.push(edit.op, edit.len);
        }
    }
    *edits = builder.finish();
    true
}

/// A stretch of a diff: an equality or a change, with the number of chars of
/// the old and of the new text it covers.
pub(crate) struct Span {
    pub(crate) equal: bool,
    pub(crate) old: usize,
    pub(crate) new: usize,
}

/// Measures the stretches of a diff of `old` and `new`, each given as whether
/// it is an equality and the bytes of the old and of the new text it covers.
///
/// Lengths are compared in chars, as diff-match-patch does, so that text in a
/// script with long encodings is not taken for more than it is. An equality is
/// measured only as far as it matters: one longer than all the changes put
/// together cannot be coincidental, however much longer it is.
pub(crate) fn spans(stretches: &[(bool, usize, usize)], old: &str, new: &str) -> Vec<Span> {
    let mut spans = Vec::with_capacity(stretches.len());
    let mut changed = 0;
    let (mut old_at, mut new_at) = (0, 0);
    for &(equal, old_len, new_len) in stretches {
        let mut span = Span {
            equal,
            old: 0,
            new: 0,
        };
        if !equal {
            span.old = old[old_at..old_at + old_len].chars().count();
            span.new = new[new_at..new_at + new_len].chars().count();
            changed += span.old + span.new;
        }
        spans.push(span);
        old_at += old_len;
        new_at += new_len;
    }
    let mut old_at = 0;
    for (span, &(_, old_len, _)) in spans.iter_mut().zip(stretches) {
        if span.equal {
            span.old = chars_up_to(&old[old_at..old_at + old_len], changed + 1);
            span.new = span.old;
        }
        old_at += old_len;
    }
    spans
}

/// The number of chars of `text`, or `cap` if that is smaller.
fn chars_up_to(text: &str, cap: usize) -> usize {
    // A char is at most four bytes, so a text this long has `cap` chars or
    // more: no need to read it. Otherwise it is short enough to count.
    if text.len() / 4 >= cap {
        return cap;
    }
    text.chars().count().min(cap)
}

/// Flags each equality that is no longer than the changes before and after it,
/// counting an equality already flagged as part of the change around it.
///
/// diff-match-patch does this by going back to the start of the changes
/// before an equality each time it flags one, and reading them again. That
/// takes time in proportion to the square of the number of spans when most
/// equalities are flagged. This gives the same flags in one pass: the sizes
/// are summed up front, so no span is read twice.
pub(crate) fn coincidental_equalities(spans: &[Span]) -> Vec<bool> {
    // The chars of old and of new text before each span, to get the size of
    // the changes in any stretch by a subtraction. A flagged equality counts
    // as deleted and inserted, and a stretch never holds an unflagged one.
    let mut old_before = Vec::with_capacity(spans.len() + 1);
    let mut new_before = Vec::with_capacity(spans.len() + 1);
    let (mut old_chars, mut new_chars) = (0, 0);
    for span in spans {
        old_before.push(old_chars);
        new_before.push(new_chars);
        old_chars += span.old;
        new_chars += span.new;
    }
    old_before.push(old_chars);
    new_before.push(new_chars);
    let changed = |from: usize, to: usize| {
        (old_before[to] - old_before[from]).max(new_before[to] - new_before[from])
    };

    let mut coincidental = vec![false; spans.len()];
    // The equalities that may still be flagged, by index.
    let mut candidates: Vec<usize> = Vec::new();
    for (i, span) in spans.iter().enumerate() {
        if span.equal {
            candidates.push(i);
            continue;
        }
        // A change has just grown: look at the equality before it. Flagging
        // it merges the changes on both sides of it, which can make the
        // equality before that one coincidental in turn.
        while let Some(&equality) = candidates.last() {
            let previous = candidates
                .len()
                .checked_sub(2)
                .map_or(0, |below| candidates[below] + 1);
            let len = spans[equality].old;
            if len > changed(previous, equality) || len > changed(equality + 1, i + 1) {
                break;
            }
            coincidental[equality] = true;
            candidates.pop();
        }
    }
    coincidental
}

/// Slides each edit that sits alone between two equalities to the position
/// where its ends fall on the most natural boundaries, as diff-match-patch's
/// `diff_cleanupSemanticLossless`. The script may then hold consecutive edits
/// of one kind.
fn align_edits_to_boundaries(edits: &mut Vec<Edit>, old: &str, new: &str) {
    if !has_lone_edit(edits) {
        return;
    }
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
        let (text, at) = if op == Op::Delete {
            (old, old_at)
        } else {
            (new, new_at)
        };
        let before = match out.last() {
            Some(Edit { op: Op::Equal, len }) => *len,
            _ => 0,
        };
        let after = match edits.get(i) {
            Some(Edit { op: Op::Equal, len }) => *len,
            _ => 0,
        };
        let mut shift = 0;
        if before > 0 && after > 0 {
            let best = best_edit_start(text, at - before, at, at + len, at + len + after);
            if best != at {
                // Grow one equality and shrink the other by the shift.
                if best == at - before {
                    out.pop();
                } else {
                    out.last_mut().expect("there is an equality before").len = best - (at - before);
                }
                if best == at + after {
                    i += 1;
                } else {
                    edits[i].len = at + after - best;
                }
                shift = best as isize - at as isize;
            }
        }
        out.push(Edit { op, len });
        old_at = old_at.wrapping_add_signed(shift);
        new_at = new_at.wrapping_add_signed(shift);
        *(if op == Op::Delete {
            &mut old_at
        } else {
            &mut new_at
        }) += len;
    }
    *edits = out;
}

/// Where an edit should start, among the positions it can slide to.
///
/// The edit is `text[edit_start..edit_end]`, with the equality before it
/// starting at `start` and the one after it ending at `end`.
fn best_edit_start(
    text: &str,
    start: usize,
    edit_start: usize,
    edit_end: usize,
    end: usize,
) -> usize {
    let len = edit_end - edit_start;
    let score = |at: usize| {
        boundary_score(&text[start..at], &text[at..at + len])
            + boundary_score(&text[at..at + len], &text[at + len..end])
    };

    // First slide the edit as far left as it goes...
    let (_, _, common) = split_common_suffix(&text[start..edit_start], &text[edit_start..edit_end]);
    let mut at = edit_start - common.len();
    // ...then step right one char at a time, looking for the best fit.
    let mut best = at;
    let mut best_score = score(at);
    while let (Some(first), Some(next)) = (
        text[at..].chars().next(),
        text[at + len..end].chars().next(),
    ) && first == next
    {
        at += first.len_utf8();
        let score = score(at);
        // `>=` prefers trailing over leading whitespace in an edit.
        if score >= best_score {
            best = at;
            best_score = score;
        }
    }
    best
}

/// How natural a place to split the boundary between `one` and `two` is, from
/// 0 (inside a word) to 6 (at an end of the text).
fn boundary_score(one: &str, two: &str) -> u32 {
    let (Some(last), Some(first)) = (one.chars().next_back(), two.chars().next()) else {
        return 6;
    };
    // Unlike diff-match-patch, letters and digits of any script count as
    // part of a word, so `é` is not taken for punctuation.
    let punctuation = |c: char| !c.is_alphanumeric();
    let line_break = |c: char| c == '\n' || c == '\r';
    let blank_line = one.ends_with("\n\n")
        || one.ends_with("\n\r\n")
        || ["\n\n", "\n\r\n", "\r\n\n", "\r\n\r\n"]
            .iter()
            .any(|blank| two.starts_with(blank));

    if blank_line {
        5
    } else if line_break(last) || line_break(first) {
        4
    } else if punctuation(last) && !last.is_whitespace() && first.is_whitespace() {
        // The end of a sentence.
        3
    } else if last.is_whitespace() || first.is_whitespace() {
        2
    } else if punctuation(last) || punctuation(first) {
        1
    } else {
        0
    }
}

/// Where a deletion ends with the text its insertion starts with, or starts
/// with the text its insertion ends with, and that overlap is at least half of
/// either, keeps the overlap as an equality. Also merges consecutive edits of
/// one kind.
fn split_overlaps(edits: &mut Vec<Edit>, old: &str, new: &str) {
    // Nothing to split or merge unless two edits follow each other.
    if !edits
        .windows(2)
        .any(|run| run[0].op != Op::Equal && run[1].op != Op::Equal)
    {
        return;
    }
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
        let (mut deleted, mut inserted) = (0, 0);
        let mut change = Some(edit);
        while let Some(edit) = change {
            match edit.op {
                Op::Delete => deleted += edit.len,
                _ => inserted += edit.len,
            }
            change = runs.next_if(|next| next.op != Op::Equal);
        }
        let deletion = &old[old_at..old_at + deleted];
        let insertion = &new[new_at..new_at + inserted];
        // The overlaps in bytes, then everything in chars to compare them.
        let forward = common_overlap(deletion, insertion);
        let backward = common_overlap(insertion, deletion);
        let chars = |text: &str| text.chars().count();
        let (forward_chars, backward_chars) =
            (chars(&insertion[..forward]), chars(&deletion[..backward]));
        let overlap_chars = forward_chars.max(backward_chars);
        if overlap_chars * 2 < chars(deletion) && overlap_chars * 2 < chars(insertion) {
            builder.push(Op::Delete, deleted);
            builder.push(Op::Insert, inserted);
        } else if forward_chars >= backward_chars {
            builder.push(Op::Delete, deleted - forward);
            builder.push(Op::Equal, forward);
            builder.push(Op::Insert, inserted - forward);
        } else {
            builder.push(Op::Insert, inserted - backward);
            builder.push(Op::Equal, backward);
            builder.push(Op::Delete, deleted - backward);
        }
        old_at += deleted;
        new_at += inserted;
    }
    *edits = builder.finish();
}

/// The length in bytes of the longest suffix of `a` that is a prefix of `b`.
fn common_overlap(a: &str, b: &str) -> usize {
    let max = a.len().min(b.len());
    let (a_bytes, b_bytes) = (a.as_bytes(), b.as_bytes());
    let mut best = 0;
    let mut len = 1;
    loop {
        // An overlap is whole chars: try only suffixes that start on one.
        while len <= max && !a.is_char_boundary(a.len() - len) {
            len += 1;
        }
        if len > max {
            return best;
        }
        // Any longer overlap contains this suffix, so jump to where it first
        // occurs in `b` (diff-match-patch's `diff_commonOverlap_`).
        let Some(found) = b.find(&a[a.len() - len..]) else {
            return best;
        };
        len += found;
        if len > max {
            return best;
        }
        if found == 0 || a_bytes[a.len() - len..] == b_bytes[..len] {
            best = len;
            len += 1;
        }
    }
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

    /// The way diff-match-patch flags coincidental equalities, as a reference.
    fn coincidental_equalities_by_rescanning(spans: &[Span]) -> Vec<bool> {
        let mut coincidental = vec![false; spans.len()];
        // The equalities that may still be flagged, by index.
        let mut candidates: Vec<usize> = Vec::new();
        // The length of the latest equality, and the bytes inserted and deleted
        // before it and after it.
        let mut equality = None;
        let (mut inserted_before, mut deleted_before) = (0, 0);
        let (mut inserted_after, mut deleted_after) = (0, 0);

        let mut i = 0;
        while i < spans.len() {
            let span = &spans[i];
            i += 1;
            if span.equal && !coincidental[i - 1] {
                candidates.push(i - 1);
                (inserted_before, deleted_before) = (inserted_after, deleted_after);
                (inserted_after, deleted_after) = (0, 0);
                equality = Some(span.old);
                continue;
            }
            inserted_after += span.new;
            deleted_after += span.old;
            if equality.is_some_and(|len| {
                len <= inserted_before.max(deleted_before)
                    && len <= inserted_after.max(deleted_after)
            }) {
                let index = candidates
                    .pop()
                    .expect("the latest equality is a candidate");
                coincidental[index] = true;
                // The equality before that one now borders a larger change, so
                // look at it again: resume after the one before it.
                candidates.pop();
                i = candidates.last().map_or(0, |&index| index + 1);
                equality = None;
                (inserted_before, deleted_before) = (0, 0);
                (inserted_after, deleted_after) = (0, 0);
            }
        }
        coincidental
    }

    #[test]
    fn coincidental_equalities_are_those_diff_match_patch_flags() {
        // A small deterministic pseudo-random generator (xorshift64).
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut below = |bound: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % bound) as usize
        };
        for _ in 0..20_000 {
            // Changes and equalities in turn, as in a diff, of small sizes so
            // that many equalities are close to the sizes around them.
            let mut spans = Vec::new();
            let mut equal = below(2) == 0;
            for _ in 0..below(24) {
                let (old, new) = if equal {
                    let len = 1 + below(6);
                    (len, len)
                } else {
                    let (old, new) = (below(5), below(5));
                    (old, if old + new == 0 { 1 } else { new })
                };
                spans.push(Span { equal, old, new });
                equal = !equal;
            }
            assert_eq!(
                coincidental_equalities(&spans),
                coincidental_equalities_by_rescanning(&spans)
            );
        }
    }

    #[test]
    fn chars_are_counted_up_to_a_cap() {
        assert_eq!(chars_up_to("", 3), 0);
        assert_eq!(chars_up_to("ab", 3), 2);
        assert_eq!(chars_up_to("abc", 3), 3);
        assert_eq!(chars_up_to("abcdefghijklmnop", 3), 3);
        // Four chars of three bytes: counted, not guessed from the length.
        assert_eq!(chars_up_to("日本語の", 5), 4);
        assert_eq!(chars_up_to("日本語の", 4), 4);
        assert_eq!(chars_up_to("日本語の", 3), 3);
        assert_eq!(chars_up_to("😀😀😀", 4), 3);
        assert_eq!(chars_up_to("anything", 0), 0);
    }

    fn semantically(diff: &[(Op, &str)]) -> Vec<(Op, String)> {
        rewrite(diff, semantic)
    }

    // The cases of diff-match-patch's testDiffCleanupSemantic.

    #[test]
    fn semantic_keeps_equalities_longer_than_their_neighbours() {
        assert_eq!(semantically(&[]), []);
        let diff = [(Delete, "ab"), (Insert, "cd"), (Equal, "12"), (Delete, "e")];
        assert_eq!(semantically(&diff), owned(&diff));
        let diff = [
            (Delete, "abc"),
            (Insert, "ABC"),
            (Equal, "1234"),
            (Delete, "wxyz"),
        ];
        assert_eq!(semantically(&diff), owned(&diff));
    }

    #[test]
    fn semantic_eliminates_coincidental_equalities() {
        assert_eq!(
            semantically(&[(Delete, "a"), (Equal, "b"), (Delete, "c")]),
            owned(&[(Delete, "abc"), (Insert, "b")]),
        );
        // Eliminating one equality makes the one before it coincidental too.
        assert_eq!(
            semantically(&[
                (Delete, "ab"),
                (Equal, "cd"),
                (Delete, "e"),
                (Equal, "f"),
                (Insert, "g")
            ]),
            owned(&[(Delete, "abcdef"), (Insert, "cdfg")]),
        );
        assert_eq!(
            semantically(&[
                (Insert, "1"),
                (Equal, "A"),
                (Delete, "B"),
                (Insert, "2"),
                (Equal, "_"),
                (Insert, "1"),
                (Equal, "A"),
                (Delete, "B"),
                (Insert, "2"),
            ]),
            owned(&[(Delete, "AB_AB"), (Insert, "1A2_1A2")]),
        );
    }

    #[test]
    fn semantic_compares_lengths_in_chars() {
        // "123" is three chars between changes of two: it stays, although
        // those changes are four bytes each.
        let diff = [
            (Delete, "éé"),
            (Insert, "èè"),
            (Equal, "123"),
            (Delete, "èè"),
            (Insert, "éé"),
        ];
        assert_eq!(semantically(&diff), owned(&diff));
        // With one char less it goes.
        assert_eq!(
            semantically(&[
                (Delete, "éé"),
                (Insert, "èè"),
                (Equal, "12"),
                (Delete, "èè"),
                (Insert, "éé")
            ]),
            owned(&[(Delete, "éé12èè"), (Insert, "èè12éé")]),
        );
        // "€" is one char of the three deleted and the four inserted: less
        // than half of either, although it is three bytes of five and six.
        let diff = [(Delete, "ab€"), (Insert, "€wxy")];
        assert_eq!(semantically(&diff), owned(&diff));
    }

    #[test]
    fn semantic_aligns_edits_to_word_boundaries() {
        assert_eq!(
            semantically(&[(Equal, "The c"), (Delete, "ow and the c"), (Equal, "at.")]),
            owned(&[(Equal, "The "), (Delete, "cow and the "), (Equal, "cat.")]),
        );
    }

    #[test]
    fn semantic_splits_overlaps() {
        let diff = [(Delete, "abcxx"), (Insert, "xxdef")];
        assert_eq!(semantically(&diff), owned(&diff));
        assert_eq!(
            semantically(&[(Delete, "abcxxx"), (Insert, "xxxdef")]),
            owned(&[(Delete, "abc"), (Equal, "xxx"), (Insert, "def")]),
        );
        assert_eq!(
            semantically(&[(Delete, "xxxabc"), (Insert, "defxxx")]),
            owned(&[(Insert, "def"), (Equal, "xxx"), (Delete, "abc")]),
        );
        assert_eq!(
            semantically(&[
                (Delete, "abcd1212"),
                (Insert, "1212efghi"),
                (Equal, "----"),
                (Delete, "A3"),
                (Insert, "3BC"),
            ]),
            owned(&[
                (Delete, "abcd"),
                (Equal, "1212"),
                (Insert, "efghi"),
                (Equal, "----"),
                (Delete, "A"),
                (Equal, "3"),
                (Insert, "BC"),
            ]),
        );
    }

    fn aligned(diff: &[(Op, &str)]) -> Vec<(Op, String)> {
        rewrite(diff, align_edits_to_boundaries)
    }

    // The cases of diff-match-patch's testDiffCleanupSemanticLossless.

    #[test]
    fn align_prefers_blank_lines_then_line_breaks() {
        assert_eq!(aligned(&[]), []);
        assert_eq!(
            aligned(&[
                (Equal, "AAA\r\n\r\nBBB"),
                (Insert, "\r\nDDD\r\n\r\nBBB"),
                (Equal, "\r\nEEE")
            ]),
            owned(&[
                (Equal, "AAA\r\n\r\n"),
                (Insert, "BBB\r\nDDD\r\n\r\n"),
                (Equal, "BBB\r\nEEE")
            ]),
        );
        assert_eq!(
            aligned(&[
                (Equal, "AAA\r\nBBB"),
                (Insert, " DDD\r\nBBB"),
                (Equal, " EEE")
            ]),
            owned(&[
                (Equal, "AAA\r\n"),
                (Insert, "BBB DDD\r\n"),
                (Equal, "BBB EEE")
            ]),
        );
    }

    #[test]
    fn align_prefers_word_and_punctuation_boundaries() {
        assert_eq!(
            aligned(&[(Equal, "The c"), (Insert, "ow and the c"), (Equal, "at.")]),
            owned(&[(Equal, "The "), (Insert, "cow and the "), (Equal, "cat.")]),
        );
        assert_eq!(
            aligned(&[(Equal, "The-c"), (Insert, "ow-and-the-c"), (Equal, "at.")]),
            owned(&[(Equal, "The-"), (Insert, "cow-and-the-"), (Equal, "cat.")]),
        );
        assert_eq!(
            aligned(&[
                (Equal, "The xxx. The "),
                (Insert, "zzz. The "),
                (Equal, "yyy.")
            ]),
            owned(&[
                (Equal, "The xxx."),
                (Insert, " The zzz."),
                (Equal, " The yyy.")
            ]),
        );
    }

    #[test]
    fn align_slides_an_edit_to_either_end() {
        assert_eq!(
            aligned(&[(Equal, "a"), (Delete, "a"), (Equal, "ax")]),
            owned(&[(Delete, "a"), (Equal, "aax")]),
        );
        assert_eq!(
            aligned(&[(Equal, "xa"), (Delete, "a"), (Equal, "a")]),
            owned(&[(Equal, "xaa"), (Delete, "a")]),
        );
    }

    #[test]
    fn align_slides_by_whole_chars() {
        // Sliding left over "é " puts the edit at the very start.
        assert_eq!(
            aligned(&[(Equal, "é "), (Insert, "né "), (Equal, "x")]),
            owned(&[(Insert, "é n"), (Equal, "é x")]),
        );
        // Sliding right over " " ends the edit on a word boundary.
        assert_eq!(
            aligned(&[(Equal, "aé"), (Insert, " bé"), (Equal, " c")]),
            owned(&[(Equal, "aé "), (Insert, "bé "), (Equal, "c")]),
        );
    }

    // The cases of diff-match-patch's testDiffCommonOverlap.

    #[test]
    fn common_overlap_lengths() {
        assert_eq!(common_overlap("", "abcd"), 0);
        assert_eq!(common_overlap("abc", "abcd"), 3);
        assert_eq!(common_overlap("123456", "abcd"), 0);
        assert_eq!(common_overlap("123456xxx", "xxxabcd"), 3);
        // Some overly clever languages (C#) may treat ligatures as equal to
        // their component letters. E.g. U+FB01 == 'fi'.
        assert_eq!(common_overlap("fi", "\u{fb01}i"), 0);
    }

    #[test]
    fn common_overlap_is_whole_chars() {
        // '€' (E2 82 AC) ends with the bytes of nothing that starts "¬" (C2 AC).
        assert_eq!(common_overlap("a€", "¬b"), 0);
        assert_eq!(common_overlap("a€é", "€éb"), 5);
        assert_eq!(common_overlap("xééé", "éééé"), 6);
    }
}

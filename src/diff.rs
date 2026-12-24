use crate::cleanup;
use crate::myers::{self, Op};
use crate::script::{Builder, Edit};

/// One edit in a diff: a run of text that is kept, removed or added.
///
/// The text is borrowed from the inputs of the diff, so a diff allocates
/// nothing beyond the list of edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Diff<'a> {
    /// Text present in both the old and the new input.
    Equal(&'a str),
    /// Text present only in the old input.
    Delete(&'a str),
    /// Text present only in the new input.
    Insert(&'a str),
}

/// Computes the edits that turn `old` into `new`, for showing to people.
///
/// Concatenating the `Equal` and `Delete` edits gives back `old`; the `Equal`
/// and `Insert` edits give back `new`. No edit is empty, edits never split a
/// `char`, and no two consecutive edits are of the same kind.
///
/// This starts from the minimal diff of [`diff_minimal`] and tidies it as
/// diff-match-patch's semantic cleanup does: short matches between two larger
/// changes are dropped in favour of one change, and edits are moved onto word
/// and line boundaries where that loses nothing.
///
/// ```
/// use inkdiff::{Diff, diff, diff_minimal};
///
/// // The shortest diff keeps every letter the two words happen to share...
/// assert_eq!(
///     diff_minimal("mouse", "sofas"),
///     [
///         Diff::Delete("m"),
///         Diff::Insert("s"),
///         Diff::Equal("o"),
///         Diff::Delete("u"),
///         Diff::Insert("fa"),
///         Diff::Equal("s"),
///         Diff::Delete("e"),
///     ],
/// );
/// // ...which is harder to read than replacing the word.
/// assert_eq!(diff("mouse", "sofas"), [Diff::Delete("mouse"), Diff::Insert("sofas")]);
/// ```
pub fn diff<'a>(old: &'a str, new: &'a str) -> Vec<Diff<'a>> {
    let mut edits = minimal_script(old, new);
    cleanup::semantic(&mut edits, old, new);
    with_text(&edits, old, new)
}

/// Computes a shortest list of edits that turns `old` into `new`.
///
/// The edits have the same properties as those of [`diff`], and no other diff
/// deletes and inserts fewer `char`s in total.
pub fn diff_minimal<'a>(old: &'a str, new: &'a str) -> Vec<Diff<'a>> {
    with_text(&minimal_script(old, new), old, new)
}

fn minimal_script(old: &str, new: &str) -> Vec<Edit> {
    let mut builder = Builder::default();
    let (head, old_middle, new_middle) = split_common_prefix(old, new);
    let (old_middle, new_middle, tail) = split_common_suffix(old_middle, new_middle);

    builder.push(Op::Equal, head.len());
    if old_middle.is_ascii() && new_middle.is_ascii() {
        // One byte per char: diff the bytes directly.
        myers::diff(
            old_middle.as_bytes(),
            new_middle.as_bytes(),
            &mut |op, len| builder.push(op, len),
        );
    } else {
        let old: Vec<char> = old_middle.chars().collect();
        let new: Vec<char> = new_middle.chars().collect();
        let (mut old_at, mut new_at) = (0, 0);
        myers::diff(&old, &new, &mut |op, len| {
            // Turn the run's length in chars into a length in bytes.
            let chars = match op {
                Op::Equal | Op::Delete => &old[old_at..old_at + len],
                Op::Insert => &new[new_at..new_at + len],
            };
            if op != Op::Insert {
                old_at += len;
            }
            if op != Op::Delete {
                new_at += len;
            }
            builder.push(op, chars.iter().map(|c| c.len_utf8()).sum());
        });
    }
    builder.push(Op::Equal, tail.len());

    let mut edits = builder.finish();
    cleanup::merge(&mut edits, old, new);
    edits
}

/// Pairs each run of a script with its text.
fn with_text<'a>(edits: &[Edit], mut old: &'a str, mut new: &'a str) -> Vec<Diff<'a>> {
    let take = |text: &mut &'a str, len| {
        let (taken, rest) = text.split_at(len);
        *text = rest;
        taken
    };
    edits
        .iter()
        .map(|edit| match edit.op {
            Op::Equal => {
                take(&mut new, edit.len);
                Diff::Equal(take(&mut old, edit.len))
            }
            Op::Delete => Diff::Delete(take(&mut old, edit.len)),
            Op::Insert => Diff::Insert(take(&mut new, edit.len)),
        })
        .collect()
}

/// Splits off the longest prefix shared by `a` and `b`, returning it with the
/// remainder of each.
pub(crate) fn split_common_prefix<'a, 'b>(a: &'a str, b: &'b str) -> (&'a str, &'a str, &'b str) {
    let mut len = myers::common_prefix_len(a.as_bytes(), b.as_bytes());
    // Two different chars can start with the same bytes: back out of them.
    while !a.is_char_boundary(len) {
        len -= 1;
    }
    let (prefix, a_rest) = a.split_at(len);
    (prefix, a_rest, &b[len..])
}

/// Splits off the longest suffix shared by `a` and `b`, returning the
/// remainder of each with it.
pub(crate) fn split_common_suffix<'a, 'b>(a: &'a str, b: &'b str) -> (&'a str, &'b str, &'a str) {
    let mut len = myers::common_suffix_len(a.as_bytes(), b.as_bytes());
    // Two different chars can end with the same bytes: back out of them.
    while !a.is_char_boundary(a.len() - len) {
        len -= 1;
    }
    let (a_rest, suffix) = a.split_at(a.len() - len);
    (a_rest, &b[..b.len() - len], suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_prefix() {
        assert_eq!(split_common_prefix("abc", "xyz"), ("", "abc", "xyz"));
        assert_eq!(
            split_common_prefix("1234abc", "1234xyz"),
            ("1234", "abc", "xyz")
        );
        assert_eq!(split_common_prefix("1234", "1234xyz"), ("1234", "", "xyz"));
        assert_eq!(split_common_prefix("", "abc"), ("", "", "abc"));
    }

    #[test]
    fn common_prefix_stops_at_a_char_boundary() {
        // 'é' and 'è' share their first UTF-8 byte.
        assert_eq!(split_common_prefix("aé", "aè"), ("a", "é", "è"));
    }

    #[test]
    fn common_suffix() {
        assert_eq!(split_common_suffix("abc", "xyz"), ("abc", "xyz", ""));
        assert_eq!(
            split_common_suffix("abc1234", "xyz1234"),
            ("abc", "xyz", "1234")
        );
        assert_eq!(split_common_suffix("1234", "xyz1234"), ("", "xyz", "1234"));
        assert_eq!(split_common_suffix("", "abc"), ("", "abc", ""));
    }

    #[test]
    fn common_suffix_stops_at_a_char_boundary() {
        // '€' (E2 82 AC) and 'Ƭ' (C6 AC) share their last UTF-8 byte.
        assert_eq!(split_common_suffix("€a", "Ƭa"), ("€", "Ƭ", "a"));
    }
}

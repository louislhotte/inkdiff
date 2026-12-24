use crate::cleanup;
use crate::myers::{self, Op, TooFar};
use crate::script::{Builder, Edit};
use crate::tokens::{self, Unit};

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
/// This starts from a shortest diff and tidies it as diff-match-patch's
/// semantic cleanup does: short matches between two larger changes are dropped
/// in favour of one change, and edits are moved onto word and line boundaries
/// where that loses nothing.
///
/// When the texts differ in many places, whole lines are compared first,
/// then the words of the lines that changed, and only the words that changed
/// are compared char by char. That keeps large rewrites fast, at the price of
/// a starting diff that can be slightly longer than the one [`diff_minimal`]
/// finds.
///
/// The time this takes is in proportion to the size of the texts, however
/// different they are. Texts with so little in common that this is not enough
/// to compare all of them get a coarser diff: what was not compared is
/// reported as replaced.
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
    let mut edits = script(old, new, Search::Fast);
    cleanup::semantic(&mut edits, old, new);
    with_text(&edits, old, new)
}

/// Computes a shortest list of edits that turns `old` into `new`.
///
/// The edits have the same properties as those of [`diff`], and no other diff
/// deletes and inserts fewer `char`s in total.
///
/// The time this takes grows with the size of the inputs multiplied by the
/// number of chars that differ, so it is slow on large texts with little in
/// common. [`diff`] does not have that problem.
pub fn diff_minimal<'a>(old: &'a str, new: &'a str) -> Vec<Diff<'a>> {
    with_text(&script(old, new, Search::Exact), old, new)
}

/// How hard to look for the shortest diff.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Search {
    /// Find a diff that deletes and inserts as few chars as can be.
    Exact,
    /// Give up on a shortest diff when the texts are too different for the
    /// search to be quick. Compare them by lines instead, then the lines that
    /// changed in the same way by words, and the words that changed by bytes.
    Fast,
    /// The same, starting from words: for lines that are known to differ.
    FastWords,
    /// Find a diff that deletes and inserts as few bytes as can be: for words
    /// that are known to differ.
    FastBytes,
}

/// How many diagonals the searches of [`diff`] may extend per byte of input,
/// so that the time it takes stays in proportion to the size of the texts
/// however different they are. Ordinary texts need a fraction of it.
const WORK_PER_BYTE: usize = 128;

/// The least work [`diff`] allows itself: enough to compare any two texts of
/// a thousand bytes in full, which takes no time worth saving.
const MIN_WORK: usize = 1 << 20;

fn script(old: &str, new: &str, search: Search) -> Vec<Edit> {
    let mut builder = Builder::default();
    let mut work = match search {
        Search::Exact => usize::MAX,
        _ => (WORK_PER_BYTE * (old.len() + new.len())).max(MIN_WORK),
    };
    push_runs(old, new, search, &mut work, &mut builder);
    let mut edits = builder.finish();
    cleanup::merge(&mut edits, old, new);
    edits
}

/// Pushes the runs of a diff of `old` and `new`.
///
/// `work` is what the searches may still spend: see [`myers::diff_within`].
/// Once it runs out, text not yet compared is pushed as replaced.
fn push_runs(old: &str, new: &str, search: Search, work: &mut usize, builder: &mut Builder) {
    let (head, old, new) = split_common_prefix(old, new);
    let (old, new, tail) = split_common_suffix(old, new);
    builder.push(Op::Equal, head.len());

    match search {
        Search::Exact => push_char_runs(old, new, builder),
        Search::Fast | Search::FastWords => {
            // A search by bytes costs about the square of the number of edits
            // and comparing by tokens about the length of the texts: allow
            // the first while it is the cheaper one.
            let max_d = (old.len() + new.len()).isqrt();
            if push_byte_runs(old, new, max_d, work, builder).is_err() {
                let unit = if search == Search::Fast {
                    Unit::Lines
                } else {
                    Unit::Words
                };
                push_token_runs(old, new, unit, work, builder);
            }
        }
        Search::FastBytes => {
            if push_byte_runs(old, new, usize::MAX, work, builder).is_err() {
                // Out of work.
                builder.push(Op::Delete, old.len());
                builder.push(Op::Insert, new.len());
            }
        }
    }
    builder.push(Op::Equal, tail.len());
}

/// Pushes the runs of a diff of `old` and `new` that deletes and inserts as
/// few chars as can be.
fn push_char_runs(old: &str, new: &str, builder: &mut Builder) {
    let mut unlimited = usize::MAX;
    let searched = if old.is_ascii() && new.is_ascii() {
        // One byte per char: diff the bytes directly.
        myers::diff_within(
            old.as_bytes(),
            new.as_bytes(),
            usize::MAX,
            &mut unlimited,
            &mut |op, len| builder.push(op, len),
        )
    } else {
        let old: Vec<char> = old.chars().collect();
        let new: Vec<char> = new.chars().collect();
        let (mut old_at, mut new_at) = (0, 0);
        myers::diff_within(&old, &new, usize::MAX, &mut unlimited, &mut |op, len| {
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
        })
    };
    debug_assert_eq!(searched, Ok(()));
}

/// Pushes the runs of a diff of `old` and `new` that deletes and inserts as
/// few bytes as can be, within the limits of [`myers::diff_within`].
///
/// Comparing bytes needs no decoding and no check that the texts are ASCII.
/// The price is that a diff of bytes can keep some bytes of a char and change
/// the others, when two different chars share bytes. Such chars are pushed as
/// changed as a whole, which is why the result can be longer than a shortest
/// diff by chars.
fn push_byte_runs(
    old: &str,
    new: &str,
    max_d: usize,
    work: &mut usize,
    builder: &mut Builder,
) -> Result<(), TooFar> {
    // Where the next run starts in `old`.
    let mut old_at = 0;
    myers::diff_within(
        old.as_bytes(),
        new.as_bytes(),
        max_d,
        work,
        &mut |op, len| match op {
            Op::Delete => {
                builder.push(op, len);
                old_at += len;
            }
            Op::Insert => builder.push(op, len),
            Op::Equal => {
                // Keep the whole chars of the run. The bytes before its first
                // char boundary and after its last belong to chars that changed.
                // Those boundaries are the same in `new`, where the bytes are.
                let end = old_at + len;
                let mut first = old_at;
                while first < end && !old.is_char_boundary(first) {
                    first += 1;
                }
                let mut last = end;
                while !old.is_char_boundary(last) && last > first {
                    last -= 1;
                }
                let (before, after) = (first - old_at, end - last);
                builder.push(Op::Delete, before);
                builder.push(Op::Insert, before);
                builder.push(Op::Equal, last - first);
                builder.push(Op::Delete, after);
                builder.push(Op::Insert, after);
                old_at = end;
            }
        },
    )
}

/// Pushes the runs of a diff of `old` and `new` found by comparing whole
/// tokens first, then the tokens that changed more closely.
fn push_token_runs(old: &str, new: &str, unit: Unit, work: &mut usize, builder: &mut Builder) {
    let (mut old_at, mut new_at) = (0, 0);
    for block in tokens::blocks(old, new, unit, work) {
        let old = &old[old_at..old_at + block.old];
        let new = &new[new_at..new_at + block.new];
        old_at += block.old;
        new_at += block.new;
        if !block.same {
            // Some tokens replaced by others: compare the two as a whole,
            // by smaller tokens if need be.
            let search = match unit {
                Unit::Lines => Search::FastWords,
                Unit::Words => Search::FastBytes,
            };
            push_runs(old, new, search, work, builder);
        } else if old == new {
            builder.push(Op::Equal, old.len());
        } else {
            // The same lines but for the whitespace around some of them.
            for (old, new) in old.split_inclusive('\n').zip(new.split_inclusive('\n')) {
                push_runs(old, new, Search::FastBytes, work, builder);
            }
        }
    }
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

    /// The bytes a script deletes and inserts.
    fn edit_bytes(edits: &[Edit]) -> usize {
        edits
            .iter()
            .filter(|edit| edit.op != Op::Equal)
            .map(|edit| edit.len)
            .sum()
    }

    // The line mode cases of diff-match-patch's testDiffMain.

    #[test]
    fn fast_search_matches_exact_search_on_simple_texts() {
        let old = "1234567890\n".repeat(13);
        let new = "abcdefghij\n".repeat(13);
        assert_eq!(
            script(&old, &new, Search::Fast),
            script(&old, &new, Search::Exact)
        );

        // No line feeds at all.
        let old = "1234567890".repeat(13);
        let new = "abcdefghij".repeat(13);
        assert_eq!(
            script(&old, &new, Search::Fast),
            script(&old, &new, Search::Exact)
        );
    }

    #[test]
    fn fast_search_rebuilds_overlapping_lines() {
        let old = "1234567890\n".repeat(13);
        let new = "abcdefghij\n1234567890\n1234567890\n1234567890\n".repeat(3) + "abcdefghij\n";
        let (mut rebuilt_old, mut rebuilt_new) = (String::new(), String::new());
        for edit in with_text(&script(&old, &new, Search::Fast), &old, &new) {
            match edit {
                Diff::Equal(text) => {
                    rebuilt_old += text;
                    rebuilt_new += text;
                }
                Diff::Delete(text) => rebuilt_old += text,
                Diff::Insert(text) => rebuilt_new += text,
            }
        }
        assert_eq!((rebuilt_old, rebuilt_new), (old, new));
    }

    #[test]
    fn fast_search_compares_one_long_line_by_words() {
        // No line feed, and every fifth word replaced: too many edits for the
        // limited char search, and comparing lines finds a single block.
        let words: Vec<String> = (0..400).map(|i| format!("word{}", i % 37)).collect();
        let old = words.join(" ");
        let new: Vec<String> = words
            .iter()
            .enumerate()
            .map(|(i, word)| {
                if i % 5 == 0 {
                    format!("other{i}")
                } else {
                    word.clone()
                }
            })
            .collect();
        let new = new.join(" ");

        let exact = script(&old, &new, Search::Exact);
        let limit = (old.len() + new.len()).isqrt();
        assert!(
            exact.len() > 4 * limit,
            "too few edits for the fast search to give up on chars"
        );
        assert_eq!(
            edit_bytes(&script(&old, &new, Search::Fast)),
            edit_bytes(&exact)
        );
    }

    #[test]
    fn fast_search_lines_up_reindented_text() {
        // Every line changes, most only by their indentation: comparing whole
        // lines byte for byte would find nothing to hold on to.
        let body: String = (0..120)
            .map(|i| format!("let value_{i} = compute({i}) + offset;\n"))
            .collect();
        let old = format!("impl Thing {{\n{}}}\n", body.replace("let", "        let"));
        let new = body.replace("let", "    let").replace("offset", "base") + "// moved out\n";

        let exact = script(&old, &new, Search::Exact);
        let limit = (old.len() + new.len()).isqrt();
        assert!(
            exact.len() > 4 * limit,
            "too few edits for the fast search to give up on chars"
        );
        assert_eq!(
            edit_bytes(&script(&old, &new, Search::Fast)),
            edit_bytes(&exact)
        );
    }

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

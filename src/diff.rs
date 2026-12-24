use crate::myers::{self, Op};

/// One edit in a diff: a run of text that is kept, removed or added.
///
/// The text is borrowed from the inputs of [`diff`], so a diff allocates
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

/// Computes the edits that turn `old` into `new`.
///
/// Concatenating the `Equal` and `Delete` edits gives back `old`; the `Equal`
/// and `Insert` edits give back `new`. No edit is empty, edits never split a
/// `char`, and no two consecutive edits are of the same kind.
///
/// The diff is minimal: no other diff deletes and inserts fewer `char`s in
/// total.
pub fn diff<'a>(old: &'a str, new: &'a str) -> Vec<Diff<'a>> {
    let mut builder = Builder {
        old,
        new,
        equal: 0,
        deleted: 0,
        inserted: 0,
        edits: Vec::new(),
    };
    let (head, old, new) = split_common_prefix(old, new);
    let (old, new, tail) = split_common_suffix(old, new);

    builder.push(Op::Equal, head.len());
    if old.is_ascii() && new.is_ascii() {
        // One byte per char: diff the bytes directly.
        myers::diff(old.as_bytes(), new.as_bytes(), &mut |op, len| {
            builder.push(op, len)
        });
    } else {
        let old: Vec<char> = old.chars().collect();
        let new: Vec<char> = new.chars().collect();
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
    builder.finish()
}

/// Collects runs, given in order with their length in bytes, into edits.
///
/// Consecutive runs of the same kind are merged, and a deletion always comes
/// before the insertion that replaces it.
struct Builder<'a> {
    /// What is left of each input after the edits pushed so far.
    old: &'a str,
    new: &'a str,
    /// Bytes pushed but not yet turned into edits. Either `equal` is zero or
    /// both `deleted` and `inserted` are.
    equal: usize,
    deleted: usize,
    inserted: usize,
    edits: Vec<Diff<'a>>,
}

impl<'a> Builder<'a> {
    fn push(&mut self, op: Op, len: usize) {
        if len == 0 {
            return;
        }
        if (op == Op::Equal) != (self.equal > 0) {
            self.flush();
        }
        match op {
            Op::Equal => self.equal += len,
            Op::Delete => self.deleted += len,
            Op::Insert => self.inserted += len,
        }
    }

    fn flush(&mut self) {
        if self.equal > 0 {
            let (text, rest) = self.old.split_at(self.equal);
            self.edits.push(Diff::Equal(text));
            self.old = rest;
            self.new = &self.new[self.equal..];
            self.equal = 0;
        }
        if self.deleted > 0 {
            let (text, rest) = self.old.split_at(self.deleted);
            self.edits.push(Diff::Delete(text));
            self.old = rest;
            self.deleted = 0;
        }
        if self.inserted > 0 {
            let (text, rest) = self.new.split_at(self.inserted);
            self.edits.push(Diff::Insert(text));
            self.new = rest;
            self.inserted = 0;
        }
    }

    fn finish(mut self) -> Vec<Diff<'a>> {
        self.flush();
        self.edits
    }
}

/// Splits off the longest prefix shared by `a` and `b`, returning it with the
/// remainder of each.
fn split_common_prefix<'a, 'b>(a: &'a str, b: &'b str) -> (&'a str, &'a str, &'b str) {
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
fn split_common_suffix<'a, 'b>(a: &'a str, b: &'b str) -> (&'a str, &'b str, &'a str) {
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

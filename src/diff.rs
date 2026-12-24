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
/// and `Insert` edits give back `new`. No edit is empty, and edits never split
/// a `char`.
///
/// The shared prefix and suffix are kept; whatever lies between them is
/// reported as one deletion followed by one insertion.
pub fn diff<'a>(old: &'a str, new: &'a str) -> Vec<Diff<'a>> {
    let (head, old, new) = split_common_prefix(old, new);
    let (old, new, tail) = split_common_suffix(old, new);

    [
        Diff::Equal(head),
        Diff::Delete(old),
        Diff::Insert(new),
        Diff::Equal(tail),
    ]
    .into_iter()
    .filter(|edit| {
        let (Diff::Equal(text) | Diff::Delete(text) | Diff::Insert(text)) = edit;
        !text.is_empty()
    })
    .collect()
}

/// Splits off the longest prefix shared by `a` and `b`, returning it with the
/// remainder of each.
fn split_common_prefix<'a, 'b>(a: &'a str, b: &'b str) -> (&'a str, &'a str, &'b str) {
    let len = a
        .char_indices()
        .zip(b.chars())
        .find(|&((_, x), y)| x != y)
        .map_or(a.len().min(b.len()), |((at, _), _)| at);
    let (prefix, a_rest) = a.split_at(len);
    (prefix, a_rest, &b[len..])
}

/// Splits off the longest suffix shared by `a` and `b`, returning the
/// remainder of each with it.
fn split_common_suffix<'a, 'b>(a: &'a str, b: &'b str) -> (&'a str, &'b str, &'a str) {
    let len: usize = a
        .chars()
        .rev()
        .zip(b.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum();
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

//! Diffing by whole lines.
//!
//! When two texts differ in thousands of places, comparing them char by char
//! is slow. Comparing them line by line first is fast, and leaves only the
//! lines that changed to compare char by char. This is the idea of
//! diff-match-patch's `diff_lineMode`, with one difference: lines are matched
//! regardless of the whitespace around them, so that re-indented text still
//! lines up.

use std::collections::HashMap;

use crate::cleanup::{Span, coincidental_equalities};
use crate::myers::{self, Op};

/// A number of whole lines of the old text and the lines of the new text they
/// correspond to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Block {
    /// Whether both sides have the same lines, give or take the whitespace
    /// around each. Otherwise one side replaces the other.
    pub(crate) same: bool,
    /// The length of each side in bytes.
    pub(crate) old: usize,
    pub(crate) new: usize,
}

/// Splits `old` and `new` into the blocks of a shortest diff of their lines.
///
/// Lines that match only by chance, such as blank ones between two rewritten
/// passages, do not get a block of their own: they are part of the
/// replacement around them.
pub(crate) fn blocks(old: &str, new: &str) -> Vec<Block> {
    // The same line gets the same id in both texts.
    let mut ids = HashMap::new();
    let old = Lines::new(old, &mut ids);
    let new = Lines::new(new, &mut ids);

    let mut blocks: Vec<Block> = Vec::new();
    let (mut old_at, mut new_at) = (0, 0);
    myers::diff(&old.ids, &new.ids, &mut |op, len| {
        let mut block = Block {
            same: op == Op::Equal,
            old: 0,
            new: 0,
        };
        if op != Op::Insert {
            block.old = old.ends[old_at + len] - old.ends[old_at];
            old_at += len;
        }
        if op != Op::Delete {
            block.new = new.ends[new_at + len] - new.ends[new_at];
            new_at += len;
        }
        push(&mut blocks, block);
    });

    let spans: Vec<Span> = blocks
        .iter()
        .map(|block| Span {
            equal: block.same,
            old: block.old,
            new: block.new,
        })
        .collect();
    let coincidental = coincidental_equalities(&spans);
    let mut merged = Vec::new();
    for (block, coincidental) in blocks.into_iter().zip(coincidental) {
        push(
            &mut merged,
            Block {
                same: block.same && !coincidental,
                ..block
            },
        );
    }
    merged
}

/// Appends `block`, merging it into the last one if they are of one kind.
fn push(blocks: &mut Vec<Block>, block: Block) {
    match blocks.last_mut() {
        Some(last) if last.same == block.same => {
            last.old += block.old;
            last.new += block.new;
        }
        _ => blocks.push(block),
    }
}

/// A text as a sequence of lines.
struct Lines {
    /// The id of each line.
    ids: Vec<u32>,
    /// Where each line ends in the text, in bytes, after a leading 0.
    ends: Vec<usize>,
}

impl Lines {
    /// Splits `text` after each line feed, giving every line an id in `ids`
    /// that it shares with the lines that differ only by the whitespace
    /// around them.
    fn new<'a>(text: &'a str, ids: &mut HashMap<&'a str, u32>) -> Self {
        let mut lines = Lines {
            ids: Vec::new(),
            ends: vec![0],
        };
        let mut end = 0;
        for line in text.split_inclusive('\n') {
            let next = ids.len() as u32;
            lines.ids.push(*ids.entry(line.trim()).or_insert(next));
            end += line.len();
            lines.ends.push(end);
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(old: usize, new: usize) -> Block {
        Block {
            same: true,
            old,
            new,
        }
    }

    fn replaced(old: usize, new: usize) -> Block {
        Block {
            same: false,
            old,
            new,
        }
    }

    #[test]
    fn whole_lines_are_kept_deleted_or_inserted() {
        assert_eq!(
            blocks("aaa\nb\nccc\n", "aaa\nccc\n"),
            [same(4, 4), replaced(2, 0), same(4, 4)]
        );
        assert_eq!(
            blocks("aaa\nccc\n", "aaa\nb\nccc\n"),
            [same(4, 4), replaced(0, 2), same(4, 4)]
        );
        // A line that changed at all is replaced as a whole.
        assert_eq!(
            blocks("aaa\nbbb\nccc\n", "aaa\nbxb\nccc\n"),
            [same(4, 4), replaced(4, 4), same(4, 4)]
        );
    }

    #[test]
    fn the_last_line_may_lack_a_line_feed() {
        assert_eq!(
            blocks("aaa\nbbb", "aaa\nbbb\nc"),
            [same(7, 8), replaced(0, 1)]
        );
        assert_eq!(blocks("", "a\n"), [replaced(0, 2)]);
        assert_eq!(blocks("", ""), []);
    }

    #[test]
    fn lengths_are_in_bytes() {
        assert_eq!(blocks("ééé\nb\n", "ééé\nç\n"), [same(7, 7), replaced(2, 3)]);
    }

    #[test]
    fn lines_match_whatever_the_whitespace_around_them() {
        assert_eq!(
            blocks("if x {\n    yyyy();\n}\n", "if x {\n\tyyyy();  \r\n}\n"),
            [same(21, 21)]
        );
        assert_eq!(
            blocks("aaaa\nbbbb\ncccc\n", "  aaaa\nxxxx\n  cccc\n"),
            [same(5, 7), replaced(5, 5), same(5, 7)],
        );
    }

    #[test]
    fn a_line_matching_by_chance_is_part_of_the_replacement() {
        // The blank line is shorter than the changes on both sides of it.
        assert_eq!(
            blocks("aaaa\n\nbbbb\n", "xxxx\n\nyyyy\n"),
            [replaced(11, 11)]
        );
        // This one is not.
        assert_eq!(
            blocks("aaaa\nsame line\nbbbb\n", "xxxx\nsame line\nyyyy\n"),
            [replaced(5, 5), same(10, 10), replaced(5, 5)],
        );
    }
}

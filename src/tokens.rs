//! Diffing by tokens: whole lines, or whole words.
//!
//! When two texts differ in thousands of places, comparing them char by char
//! is slow. Comparing them token by token first is fast, and leaves only the
//! tokens that changed to compare char by char.
//!
//! Comparing by lines is the idea of diff-match-patch's `diff_lineMode`, with
//! one difference: lines are matched regardless of the whitespace around
//! them, so that re-indented text still lines up.

use std::collections::HashMap;

use crate::cleanup::{coincidental_equalities, spans};
use crate::myers::{self, Op};

/// What a text is cut into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unit {
    /// Lines, each with its line feed. Two lines are the same token if they
    /// differ only by the whitespace around them.
    Lines,
    /// Runs of letters, digits and `_`; runs of whitespace; and every other
    /// char on its own, including each char of Chinese and Japanese text.
    Words,
}

/// Some whole tokens of the old text and the tokens of the new text they
/// correspond to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Block {
    /// Whether both sides are the same tokens. Otherwise one side replaces
    /// the other.
    pub(crate) same: bool,
    /// The length of each side in bytes. The two can differ in a block of
    /// the same lines, by the whitespace around each line.
    pub(crate) old: usize,
    pub(crate) new: usize,
}

/// Splits `old` and `new` into the blocks of a shortest diff of their tokens.
///
/// Tokens that match only by chance, such as a blank line between two
/// rewritten passages, do not get a block of their own: they are part of the
/// replacement around them.
///
/// The search is given work in proportion to the number of tokens: see
/// [`myers::work_for`]. Tokens it did not get to compare are part of a
/// replacement.
pub(crate) fn blocks(old: &str, new: &str, unit: Unit) -> Vec<Block> {
    let (old_text, new_text) = (old, new);
    // The same token gets the same id in both texts.
    let mut ids = HashMap::new();
    let old = Tokens::new(old, unit, &mut ids);
    let new = Tokens::new(new, unit, &mut ids);

    // A token that is in one text only cannot be kept: leave those out of
    // the search. Texts with little in common are then quick to compare.
    let mut seen = vec![0u8; ids.len()];
    for &id in &old.ids {
        seen[id as usize] |= 1;
    }
    for &id in &new.ids {
        seen[id as usize] |= 2;
    }
    let old_shared = old.shared(&seen);
    let new_shared = new.shared(&seen);

    // The tokens to keep, as their positions in the old and the new text.
    let mut kept: Vec<(usize, usize)> = Vec::new();
    let (mut old_at, mut new_at) = (0, 0);
    let (old_ids, new_ids) = (old.ids_at(&old_shared), new.ids_at(&new_shared));
    let mut work = myers::work_for(old_ids.len() + new_ids.len());
    // If even the first search runs out of work, no token is kept.
    let _ = myers::diff_within(&old_ids, &new_ids, usize::MAX, &mut work, &mut |op, len| {
        if op == Op::Equal {
            kept.extend(
                old_shared[old_at..old_at + len]
                    .iter()
                    .copied()
                    .zip(new_shared[new_at..].iter().copied()),
            );
        }
        if op != Op::Insert {
            old_at += len;
        }
        if op != Op::Delete {
            new_at += len;
        }
    });

    let mut blocks: Vec<Block> = Vec::new();
    // The tokens before these are in a block already.
    let (mut old_done, mut new_done) = (0, 0);
    // The end of both texts stands in for a last kept token.
    let end = (old.ids.len(), new.ids.len());
    for (old_token, new_token) in kept.into_iter().chain([end]) {
        // Whatever lies between two kept tokens is replaced.
        let (old_gap, new_gap) = (
            old.bytes(old_done..old_token),
            new.bytes(new_done..new_token),
        );
        if old_gap > 0 || new_gap > 0 {
            push(
                &mut blocks,
                Block {
                    same: false,
                    old: old_gap,
                    new: new_gap,
                },
            );
        }
        if (old_token, new_token) != end {
            let (old, new) = (
                old.bytes(old_token..old_token + 1),
                new.bytes(new_token..new_token + 1),
            );
            push(
                &mut blocks,
                Block {
                    same: true,
                    old,
                    new,
                },
            );
        }
        (old_done, new_done) = (old_token + 1, new_token + 1);
    }

    let stretches: Vec<_> = blocks
        .iter()
        .map(|block| (block.same, block.old, block.new))
        .collect();
    let coincidental = coincidental_equalities(&spans(&stretches, old_text, new_text));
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

/// A text as a sequence of tokens.
struct Tokens {
    /// The id of each token.
    ids: Vec<u32>,
    /// Where each token ends in the text, in bytes, after a leading 0.
    ends: Vec<usize>,
}

impl Tokens {
    /// The positions of the tokens that `seen` says are in both texts.
    fn shared(&self, seen: &[u8]) -> Vec<usize> {
        (0..self.ids.len())
            .filter(|&at| seen[self.ids[at] as usize] == 3)
            .collect()
    }

    /// The ids of the tokens at `positions`.
    fn ids_at(&self, positions: &[usize]) -> Vec<u32> {
        positions.iter().map(|&at| self.ids[at]).collect()
    }

    /// The length in bytes of a range of tokens.
    fn bytes(&self, tokens: std::ops::Range<usize>) -> usize {
        self.ends[tokens.end] - self.ends[tokens.start]
    }

    /// Cuts `text` into tokens, giving every distinct token an id in `ids`.
    fn new<'a>(text: &'a str, unit: Unit, ids: &mut HashMap<&'a str, u32>) -> Self {
        let mut tokens = Tokens {
            ids: Vec::new(),
            ends: vec![0],
        };
        let mut add = |end: usize, key: &'a str| {
            let next = ids.len() as u32;
            tokens.ids.push(*ids.entry(key).or_insert(next));
            tokens.ends.push(end);
        };
        match unit {
            Unit::Lines => {
                let mut end = 0;
                for line in text.split_inclusive('\n') {
                    end += line.len();
                    add(end, line.trim());
                }
            }
            Unit::Words => {
                let mut start = 0;
                while start < text.len() {
                    let (kind, mut end) = CharKind::at(text, start);
                    while kind != CharKind::Other && end < text.len() {
                        let (next, after) = CharKind::at(text, end);
                        if next != kind {
                            break;
                        }
                        end = after;
                    }
                    add(end, &text[start..end]);
                    start = end;
                }
            }
        }
        tokens
    }
}

/// What a char is to a word.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CharKind {
    /// Part of a word: a letter or digit of any script written with spaces
    /// between words, or `_`.
    Word,
    Space,
    /// A token of its own: punctuation, symbols, and the chars of scripts
    /// written without spaces, where a char is about what a word is here.
    Other,
}

impl CharKind {
    /// The kind of the char that starts at byte `at` of `text`, and where the
    /// char ends.
    fn at(text: &str, at: usize) -> (CharKind, usize) {
        let byte = text.as_bytes()[at];
        if byte.is_ascii() {
            let kind = if byte.is_ascii_alphanumeric() || byte == b'_' {
                CharKind::Word
            } else if byte.is_ascii_whitespace() {
                CharKind::Space
            } else {
                CharKind::Other
            };
            return (kind, at + 1);
        }
        let c = text[at..]
            .chars()
            .next()
            .expect("`at` is before the end of `text`");
        let kind = if c.is_whitespace() {
            CharKind::Space
        } else if c.is_alphanumeric() && !written_without_spaces(c) {
            CharKind::Word
        } else {
            CharKind::Other
        };
        (kind, at + c.len_utf8())
    }
}

/// Whether `c` belongs to Chinese or Japanese writing, where words are not
/// set apart by spaces: ideographs, kana and their fullwidth forms.
fn written_without_spaces(c: char) -> bool {
    matches!(u32::from(c), 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x2_0000..=0x3_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Unit::{Lines, Words};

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
            blocks("aaa\nb\nccc\n", "aaa\nccc\n", Lines),
            [same(4, 4), replaced(2, 0), same(4, 4)]
        );
        assert_eq!(
            blocks("aaa\nccc\n", "aaa\nb\nccc\n", Lines),
            [same(4, 4), replaced(0, 2), same(4, 4)]
        );
        // A line that changed at all is replaced as a whole.
        assert_eq!(
            blocks("aaa\nbbb\nccc\n", "aaa\nbxb\nccc\n", Lines),
            [same(4, 4), replaced(4, 4), same(4, 4)],
        );
    }

    #[test]
    fn the_last_line_may_lack_a_line_feed() {
        assert_eq!(
            blocks("aaa\nbbb", "aaa\nbbb\nc", Lines),
            [same(7, 8), replaced(0, 1)]
        );
        assert_eq!(blocks("", "a\n", Lines), [replaced(0, 2)]);
        assert_eq!(blocks("", "", Lines), []);
    }

    #[test]
    fn lengths_are_in_bytes() {
        assert_eq!(
            blocks("ééé\nb\n", "ééé\nç\n", Lines),
            [same(7, 7), replaced(2, 3)]
        );
        assert_eq!(
            blocks("ééé b", "ééé ç", Words),
            [same(7, 7), replaced(1, 2)]
        );
    }

    #[test]
    fn lines_match_whatever_the_whitespace_around_them() {
        assert_eq!(
            blocks(
                "if x {\n    yyyy();\n}\n",
                "if x {\n\tyyyy();  \r\n}\n",
                Lines
            ),
            [same(21, 21)]
        );
        assert_eq!(
            blocks("aaaa\nbbbb\ncccc\n", "  aaaa\nxxxx\n  cccc\n", Lines),
            [same(5, 7), replaced(5, 5), same(5, 7)],
        );
    }

    #[test]
    fn a_token_matching_by_chance_is_part_of_the_replacement() {
        // The blank line is shorter than the changes on both sides of it.
        assert_eq!(
            blocks("aaaa\n\nbbbb\n", "xxxx\n\nyyyy\n", Lines),
            [replaced(11, 11)]
        );
        // This one is not.
        assert_eq!(
            blocks("aaaa\nsame line\nbbbb\n", "xxxx\nsame line\nyyyy\n", Lines),
            [replaced(5, 5), same(10, 10), replaced(5, 5)],
        );
        // The same with words: the space, then a longer word.
        assert_eq!(blocks("aaaa bbbb", "xxxx yyyy", Words), [replaced(9, 9)]);
        assert_eq!(
            blocks("aaaa same_word bbbb", "xxxx same_word yyyy", Words),
            [replaced(4, 4), same(11, 11), replaced(4, 4)],
        );
    }

    #[test]
    fn texts_with_no_token_in_common_are_one_replacement() {
        assert_eq!(blocks("a\nb\nc\n", "x\ny\n", Lines), [replaced(6, 4)]);
        assert_eq!(blocks("a\nb\nc\n", "", Lines), [replaced(6, 0)]);
    }

    #[test]
    fn tokens_found_in_one_text_only_surround_the_kept_ones() {
        // Only "kept one" and "kept two" are in both texts.
        assert_eq!(
            blocks(
                "old 1\nkept one\nold 2\nold 3\nkept two\n",
                "kept one\nnew 1\nkept two\nnew 2\n",
                Lines
            ),
            [
                replaced(6, 0),
                same(9, 9),
                replaced(12, 6),
                same(9, 9),
                replaced(0, 6)
            ],
        );
    }

    #[test]
    fn words_are_letters_digits_and_underscores() {
        // "snake_case2" is one word, so changing a part replaces all of it.
        assert_eq!(
            blocks(
                "call(snake_case2, other)",
                "call(snake_case3, other)",
                Words
            ),
            [same(5, 5), replaced(11, 11), same(8, 8)],
        );
    }

    #[test]
    fn punctuation_chars_are_tokens_of_their_own() {
        // "((" is two tokens: one of them is kept.
        assert_eq!(
            blocks("long_name((x", "long_name(x", Words),
            [same(10, 10), replaced(1, 0), same(1, 1)]
        );
    }

    #[test]
    fn a_run_of_whitespace_is_one_token() {
        assert_eq!(
            blocks("first    second", "first  second", Words),
            [same(5, 5), replaced(4, 2), same(6, 6)],
        );
    }

    #[test]
    fn accented_letters_are_part_of_a_word() {
        // 'é' and 'è' share their first byte: the word must not end there.
        assert_eq!(
            blocks("café noir", "cafè noir", Words),
            [replaced(5, 5), same(5, 5)]
        );
    }

    #[test]
    fn punctuation_of_any_script_is_a_token_of_its_own() {
        // The same word with and without curly quotes around it.
        assert_eq!(
            blocks("say “hello” now", "say hello now", Words),
            [
                same(4, 4),
                replaced(3, 0),
                same(5, 5),
                replaced(3, 0),
                same(4, 4),
            ]
        );
        // '€' and '‚' share their first byte.
        assert_eq!(
            blocks("some€thing", "some‚thing", Words),
            [same(4, 4), replaced(3, 3), same(5, 5)]
        );
    }

    #[test]
    fn chinese_and_japanese_chars_are_tokens_of_their_own() {
        // Text written without spaces: one char changes, the rest is kept.
        assert_eq!(
            blocks("日本語のテキスト", "日本人のテキスト", Words),
            [same(6, 6), replaced(3, 3), same(15, 15)]
        );
        // Korean is written with spaces, so a syllable is not a word.
        assert_eq!(
            blocks("한국어 텍스트", "한국인 텍스트", Words),
            [replaced(9, 9), same(10, 10)]
        );
    }
}

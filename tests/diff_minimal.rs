mod common;

use common::{Rng, check_invariants};
use inkdiff::{Diff, diff_minimal};

#[test]
fn identical_inputs() {
    assert_eq!(diff_minimal("", ""), []);
    assert_eq!(diff_minimal("abc", "abc"), [Diff::Equal("abc")]);
}

#[test]
fn one_side_empty() {
    assert_eq!(diff_minimal("", "abc"), [Diff::Insert("abc")]);
    assert_eq!(diff_minimal("abc", ""), [Diff::Delete("abc")]);
}

#[test]
fn nothing_in_common() {
    assert_eq!(
        diff_minimal("abc", "xyz"),
        [Diff::Delete("abc"), Diff::Insert("xyz")]
    );
}

#[test]
fn pure_insertion() {
    assert_eq!(
        diff_minimal("abc", "abXc"),
        [Diff::Equal("ab"), Diff::Insert("X"), Diff::Equal("c")]
    );
    assert_eq!(
        diff_minimal("abc", "Xabc"),
        [Diff::Insert("X"), Diff::Equal("abc")]
    );
    assert_eq!(
        diff_minimal("abc", "abcX"),
        [Diff::Equal("abc"), Diff::Insert("X")]
    );
}

#[test]
fn pure_deletion() {
    assert_eq!(
        diff_minimal("abXc", "abc"),
        [Diff::Equal("ab"), Diff::Delete("X"), Diff::Equal("c")]
    );
    assert_eq!(
        diff_minimal("Xabc", "abc"),
        [Diff::Delete("X"), Diff::Equal("abc")]
    );
    assert_eq!(
        diff_minimal("abcX", "abc"),
        [Diff::Equal("abc"), Diff::Delete("X")]
    );
}

#[test]
fn replacement_in_the_middle() {
    assert_eq!(
        diff_minimal("the cat sat", "the dog sat"),
        [
            Diff::Equal("the "),
            Diff::Delete("cat"),
            Diff::Insert("dog"),
            Diff::Equal(" sat")
        ],
    );
}

#[test]
fn prefix_and_suffix_do_not_overlap() {
    assert_eq!(
        diff_minimal("aa", "a"),
        [Diff::Equal("a"), Diff::Delete("a")]
    );
    assert_eq!(
        diff_minimal("a", "aa"),
        [Diff::Equal("a"), Diff::Insert("a")]
    );
    assert_eq!(
        diff_minimal("abab", "ab"),
        [Diff::Equal("ab"), Diff::Delete("ab")]
    );
}

#[test]
fn multibyte_text_is_never_split_inside_a_char() {
    // 'é' and 'è' share their first UTF-8 byte.
    assert_eq!(
        diff_minimal("café", "cafè"),
        [Diff::Equal("caf"), Diff::Delete("é"), Diff::Insert("è")],
    );
    assert_eq!(
        diff_minimal("日本語", "日本人"),
        [Diff::Equal("日本"), Diff::Delete("語"), Diff::Insert("人")],
    );
    assert_eq!(
        diff_minimal("a😀b", "a😁b"),
        [
            Diff::Equal("a"),
            Diff::Delete("😀"),
            Diff::Insert("😁"),
            Diff::Equal("b")
        ],
    );
}

#[test]
fn separate_edits_are_found() {
    assert_eq!(
        diff_minimal("abcXdefYghi", "abcdefZghi"),
        [
            Diff::Equal("abc"),
            Diff::Delete("X"),
            Diff::Equal("def"),
            Diff::Delete("Y"),
            Diff::Insert("Z"),
            Diff::Equal("ghi"),
        ],
    );
    assert_eq!(
        diff_minimal("naïve café", "naive cafés"),
        [
            Diff::Equal("na"),
            Diff::Delete("ï"),
            Diff::Insert("i"),
            Diff::Equal("ve café"),
            Diff::Insert("s"),
        ],
    );
}

// The cases of diff-match-patch's testDiffMain that need no timeout.

#[test]
fn dmp_main_simple_insertions_and_deletions() {
    assert_eq!(
        diff_minimal("abc", "ab123c"),
        [Diff::Equal("ab"), Diff::Insert("123"), Diff::Equal("c")]
    );
    assert_eq!(
        diff_minimal("a123bc", "abc"),
        [Diff::Equal("a"), Diff::Delete("123"), Diff::Equal("bc")]
    );
    assert_eq!(
        diff_minimal("abc", "a123b456c"),
        [
            Diff::Equal("a"),
            Diff::Insert("123"),
            Diff::Equal("b"),
            Diff::Insert("456"),
            Diff::Equal("c")
        ],
    );
    assert_eq!(
        diff_minimal("a123b456c", "abc"),
        [
            Diff::Equal("a"),
            Diff::Delete("123"),
            Diff::Equal("b"),
            Diff::Delete("456"),
            Diff::Equal("c")
        ],
    );
}

#[test]
fn dmp_main_real_diffs() {
    assert_eq!(
        diff_minimal("a", "b"),
        [Diff::Delete("a"), Diff::Insert("b")]
    );
    assert_eq!(
        diff_minimal("Apples are a fruit.", "Bananas are also fruit."),
        [
            Diff::Delete("Apple"),
            Diff::Insert("Banana"),
            Diff::Equal("s are a"),
            Diff::Insert("lso"),
            Diff::Equal(" fruit."),
        ],
    );
    assert_eq!(
        diff_minimal("ax\t", "\u{0680}x\0"),
        [
            Diff::Delete("a"),
            Diff::Insert("\u{0680}"),
            Diff::Equal("x"),
            Diff::Delete("\t"),
            Diff::Insert("\0")
        ],
    );
    assert_eq!(
        diff_minimal("1ayb2", "abxab"),
        [
            Diff::Delete("1"),
            Diff::Equal("a"),
            Diff::Delete("y"),
            Diff::Equal("b"),
            Diff::Delete("2"),
            Diff::Insert("xab"),
        ],
    );
    assert_eq!(
        diff_minimal("abcy", "xaxcxabc"),
        [Diff::Insert("xaxcx"), Diff::Equal("abc"), Diff::Delete("y")]
    );
    assert_eq!(
        diff_minimal(
            "ABCDa=bcd=efghijklmnopqrsEFGHIJKLMNOefg",
            "a-bcd-efghijklmnopqrs"
        ),
        [
            Diff::Delete("ABCD"),
            Diff::Equal("a"),
            Diff::Delete("="),
            Diff::Insert("-"),
            Diff::Equal("bcd"),
            Diff::Delete("="),
            Diff::Insert("-"),
            Diff::Equal("efghijklmnopqrs"),
            Diff::Delete("EFGHIJKLMNOefg"),
        ],
    );
    assert_eq!(
        diff_minimal("a [[Pennsylvania]] and [[New", " and [[Pennsylvania]]"),
        [
            Diff::Insert(" "),
            Diff::Equal("a"),
            Diff::Insert("nd"),
            Diff::Equal(" [[Pennsylvania]]"),
            Diff::Delete(" and [[New"),
        ],
    );
}

/// The fewest chars any diff of `old` and `new` must delete and insert: the
/// chars outside a longest common subsequence, found by brute force.
fn minimal_edit_chars(old: &str, new: &str) -> usize {
    let old: Vec<char> = old.chars().collect();
    let new: Vec<char> = new.chars().collect();
    let mut lcs = vec![vec![0; new.len() + 1]; old.len() + 1];
    for i in 0..old.len() {
        for j in 0..new.len() {
            lcs[i + 1][j + 1] = if old[i] == new[j] {
                lcs[i][j] + 1
            } else {
                lcs[i][j + 1].max(lcs[i + 1][j])
            };
        }
    }
    old.len() + new.len() - 2 * lcs[old.len()][new.len()]
}

/// Checks the guarantees `diff_minimal` documents, on one pair of inputs.
fn check_guarantees(old: &str, new: &str) {
    let edit_chars = check_invariants(old, new, &diff_minimal(old, new));
    assert_eq!(
        edit_chars,
        minimal_edit_chars(old, new),
        "not minimal: {old:?} -> {new:?}"
    );
}

#[test]
fn random_diffs_are_minimal_and_rebuild_their_inputs() {
    // Small alphabets force repeats, which is where a diff has choices to
    // make. The second mixes 1, 2, 3 and 4 byte chars.
    let alphabets: [&[char]; 3] = [
        &['a', 'b'],
        &['a', 'é', '€', '😀'],
        &['a', 'b', 'c', 'd', '\n'],
    ];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for round in 0..30_000 {
        let alphabet = alphabets[round % alphabets.len()];
        let old = rng.text(alphabet, 24);
        let new = rng.text(alphabet, 24);
        check_guarantees(&old, &new);
    }
}

#[test]
fn random_small_edits_of_a_longer_text_are_minimal() {
    let alphabet = ['a', 'b', 'c', ' ', 'é'];
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for _ in 0..300 {
        let old = rng.text(&alphabet, 400);
        let new = rng.edited(&old, &alphabet, 8);
        check_guarantees(&old, &new);
    }
}

#[test]
fn every_pair_of_a_few_short_texts_is_diffed_minimally() {
    let texts = [
        "",
        "a",
        "aa",
        "abc",
        "abXc",
        "xyz",
        "café",
        "cafè",
        "日本語",
        "a😀b",
        "a\nb\n",
    ];
    for old in texts {
        for new in texts {
            check_guarantees(old, new);
        }
    }
}

mod common;

use common::{Rng, check_invariants};
use inkdiff::{Diff, diff, diff_minimal};

#[test]
fn trivial_inputs() {
    assert_eq!(diff("", ""), []);
    assert_eq!(diff("abc", "abc"), [Diff::Equal("abc")]);
    assert_eq!(diff("", "abc"), [Diff::Insert("abc")]);
    assert_eq!(diff("abc", ""), [Diff::Delete("abc")]);
}

#[test]
fn a_clean_edit_is_left_as_the_minimal_diff() {
    for (old, new) in [
        ("the cat sat", "the dog sat"),
        ("abc", "ab123c"),
        ("a123bc", "abc"),
    ] {
        assert_eq!(diff(old, new), diff_minimal(old, new), "{old:?} -> {new:?}");
    }
}

#[test]
fn coincidental_matches_inside_a_change_are_dropped() {
    assert_eq!(
        diff("mouse", "sofas"),
        [Diff::Delete("mouse"), Diff::Insert("sofas")]
    );
    assert_eq!(
        diff("The quick brown fox.", "The quick red fox."),
        [
            Diff::Equal("The quick "),
            Diff::Delete("brown"),
            Diff::Insert("red"),
            Diff::Equal(" fox.")
        ],
    );
    assert_eq!(
        diff("The cat sat on the mat.", "The dog lay on the rug."),
        [
            Diff::Equal("The "),
            Diff::Delete("cat sat"),
            Diff::Insert("dog lay"),
            Diff::Equal(" on the "),
            Diff::Delete("mat"),
            Diff::Insert("rug"),
            Diff::Equal("."),
        ],
    );
}

#[test]
fn edits_are_moved_onto_word_boundaries() {
    assert_eq!(
        diff("The cat.", "The cow and the cat."),
        [
            Diff::Equal("The "),
            Diff::Insert("cow and the "),
            Diff::Equal("cat.")
        ],
    );
    assert_eq!(
        diff("one two three", "one three"),
        [
            Diff::Equal("one "),
            Diff::Delete("two "),
            Diff::Equal("three")
        ],
    );
}

#[test]
fn edits_are_moved_onto_line_boundaries() {
    assert_eq!(
        diff(
            "fn a() {\n}\n\nfn c() {\n}\n",
            "fn a() {\n}\n\nfn b() {\n}\n\nfn c() {\n}\n"
        ),
        [
            Diff::Equal("fn a() {\n}\n\n"),
            Diff::Insert("fn b() {\n}\n\n"),
            Diff::Equal("fn c() {\n}\n")
        ],
    );
}

#[test]
fn an_overlap_between_a_deletion_and_its_insertion_is_kept() {
    assert_eq!(
        diff("abcxxx", "xxxdef"),
        [Diff::Delete("abc"), Diff::Equal("xxx"), Diff::Insert("def")],
    );
    assert_eq!(
        diff("xxxabc", "defxxx"),
        [Diff::Insert("def"), Diff::Equal("xxx"), Diff::Delete("abc")],
    );
}

#[test]
fn letters_of_any_script_are_part_of_a_word() {
    assert_eq!(
        diff("un café serré", "un café très serré"),
        [
            Diff::Equal("un café "),
            Diff::Insert("très "),
            Diff::Equal("serré")
        ],
    );
}

#[test]
fn random_diffs_keep_the_invariants() {
    let alphabets: [&[char]; 3] = [
        &['a', 'b'],
        &['a', 'é', '€', '😀', ' '],
        &['a', 'b', 'c', ' ', '.', '\n'],
    ];
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    for round in 0..30_000 {
        let alphabet = alphabets[round % alphabets.len()];
        let old = rng.text(alphabet, 30);
        let new = rng.text(alphabet, 30);
        check_invariants(&old, &new, &diff(&old, &new));
    }
}

#[test]
fn random_small_edits_of_a_longer_text_keep_the_invariants() {
    let alphabet = ['a', 'b', 'c', ' ', ' ', '.', '\n', 'é'];
    let mut rng = Rng(0x94D0_49BB_1331_11EB);
    for _ in 0..2_000 {
        let old = rng.text(&alphabet, 300);
        let new = rng.edited(&old, &alphabet, 12);
        check_invariants(&old, &new, &diff(&old, &new));
    }
}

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

#[test]
fn texts_with_nothing_in_common_are_one_replacement() {
    let old = "x".repeat(100_000);
    let new = "y".repeat(100_000);
    assert_eq!(diff(&old, &new), [Diff::Delete(&old), Diff::Insert(&new)]);
}

#[test]
fn unrelated_texts_do_not_take_time_out_of_proportion_to_their_size() {
    // A shortest diff of these would take billions of steps to find.
    let mut rng = Rng(0xA076_1D64_78BD_642F);
    let letters: Vec<char> = ('a'..='z').collect();
    let texts: [(String, String); 3] = [
        // No spaces or lines to hold on to.
        (
            rng.text(&letters, 8_000) + &"q".repeat(8_000),
            rng.text(&letters, 8_000) + &"k".repeat(8_000),
        ),
        // Words and lines, none of them shared but by chance.
        (random_prose(&mut rng, 400), random_prose(&mut rng, 400)),
        // The same few lines in two random orders.
        (shuffled_lines(&mut rng, 600), shuffled_lines(&mut rng, 600)),
    ];
    for (old, new) in &texts {
        let start = std::time::Instant::now();
        let edits = diff(old, new);
        // Seconds would be far too long already; this only has to tell
        // "bounded" from "quadratic", in a debug build on a busy machine.
        assert!(start.elapsed().as_secs() < 60, "took {:?}", start.elapsed());
        check_invariants(old, new, &edits);
    }
}

/// `lines` lines of random lowercase words.
fn random_prose(rng: &mut Rng, lines: usize) -> String {
    let letters: Vec<char> = ('a'..='z').collect();
    let mut text = String::new();
    for _ in 0..lines {
        for _ in 0..6 + rng.below(8) {
            text += &rng.text(&letters, 9);
            text.push(' ');
        }
        text.push('\n');
    }
    text
}

/// `lines` lines drawn at random from a fixed set of 200.
fn shuffled_lines(rng: &mut Rng, lines: usize) -> String {
    (0..lines)
        .map(|_| format!("this is line number {} of the set\n", rng.below(200)))
        .collect()
}

#[test]
fn chars_that_share_bytes_are_changed_as_a_whole() {
    // 'é' and 'è' share their first byte, '😀' and '😁' their first three,
    // '€' and 'Ƭ' their last.
    assert_eq!(
        diff("café", "cafè"),
        [Diff::Equal("caf"), Diff::Delete("é"), Diff::Insert("è")]
    );
    assert_eq!(
        diff("a😀b", "a😁b"),
        [
            Diff::Equal("a"),
            Diff::Delete("😀"),
            Diff::Insert("😁"),
            Diff::Equal("b")
        ],
    );
    assert_eq!(
        diff("1€2", "1Ƭ2"),
        [
            Diff::Equal("1"),
            Diff::Delete("€"),
            Diff::Insert("Ƭ"),
            Diff::Equal("2")
        ],
    );
    // Several in a row, between text that is kept.
    assert_eq!(
        diff("x éé and so èè z", "x èè and so éé z"),
        [
            Diff::Equal("x "),
            Diff::Delete("éé"),
            Diff::Insert("èè"),
            Diff::Equal(" and so "),
            Diff::Delete("èè"),
            Diff::Insert("éé"),
            Diff::Equal(" z"),
        ],
    );
}

#[test]
fn short_matches_are_judged_by_their_length_in_chars() {
    // " y " is three chars between changes of two chars each, so it is kept,
    // although those changes are four bytes each.
    assert_eq!(
        diff("x éé y èè z", "x èè y éé z"),
        [
            Diff::Equal("x "),
            Diff::Delete("éé"),
            Diff::Insert("èè"),
            Diff::Equal(" y "),
            Diff::Delete("èè"),
            Diff::Insert("éé"),
            Diff::Equal(" z"),
        ],
    );
    assert_eq!(
        diff("日本語のテキスト", "中国語のテキスト"),
        [
            Diff::Delete("日本"),
            Diff::Insert("中国"),
            Diff::Equal("語のテキスト")
        ],
    );
}

#[test]
fn heavy_edits_of_non_ascii_text_keep_the_invariants() {
    // Enough edits to go through the line, word and byte comparisons, on
    // chars of 1 to 4 bytes that share leading and trailing bytes: 'é'/'è',
    // '€'/'‚', '日'/'本', '😀'/'😁', and whitespace of more than one byte.
    let alphabet = [
        'a', 'b', ' ', ' ', '\n', '.', 'é', 'è', '€', '‚', '日', '本', '😀', '😁', '\u{a0}', '“',
        '”',
    ];
    let mut rng = Rng(0xC2B2_AE3D_27D4_EB4F);
    for round in 0..300 {
        let old = rng.text(&alphabet, 3_000);
        let new = rng.edited(&old, &alphabet, 20 + 20 * (round % 20));
        check_invariants(&old, &new, &diff(&old, &new));
        check_invariants(&new, &old, &diff(&new, &old));
    }
}

//! The diffs of a few small, realistic edits, written out in full.
//!
//! The other tests check properties that every diff must have. These pin
//! down what `diff` actually says about ordinary text, so that a change to
//! the search or the cleanup that alters its output shows up here and gets
//! looked at. When that happens on purpose, update the expected diff.

use inkdiff::{Diff, diff};

#[test]
fn prose_with_reworded_sentences_and_a_new_paragraph() {
    let old = "\
The library compares two texts and reports what changed.
It is fast on large files, because most of a file is usually the same.

Results are given as a list of edits.
";
    let new = "\
The library compares two texts and reports what was added or removed.
It is fast on large files, since most of a file usually stays the same.

A note on memory: the edits borrow from the inputs.

Results are given as a list of edits.
";
    assert_eq!(
        diff(old, new),
        [
            Diff::Equal("The library compares two texts and reports what "),
            Diff::Delete("chang"),
            Diff::Insert("was added or remov"),
            Diff::Equal("ed.\nIt is fast on large files, "),
            Diff::Delete("becaus"),
            Diff::Insert("sinc"),
            Diff::Equal("e most of a file "),
            Diff::Delete("is "),
            Diff::Equal("usually "),
            Diff::Insert("stays "),
            Diff::Equal("the same.\n\n"),
            Diff::Insert("A note on memory: the edits borrow from the inputs.\n\n"),
            Diff::Equal("Results are given as a list of edits.\n"),
        ],
    );
}

#[test]
fn code_with_a_method_moved_out_of_its_impl_block() {
    let old = "\
impl Counter {
    fn add(&mut self, n: u32) {
        self.total += n;
        self.calls += 1;
    }

    fn reset(&mut self) {
        self.total = 0;
    }
}
";
    let new = "\
fn add(counter: &mut Counter, n: u32) {
    counter.total += n;
    counter.calls += 1;
}

impl Counter {
    fn reset(&mut self) {
        self.total = 0;
        self.calls = 0;
    }
}
";
    assert_eq!(
        diff(old, new),
        [
            Diff::Delete("impl Counter {\n    fn add(&mut self"),
            Diff::Insert("fn add(counter: &mut Counter"),
            Diff::Equal(", n: u32) {\n    "),
            Diff::Delete("    self"),
            Diff::Insert("counter"),
            Diff::Equal(".total += n;\n    "),
            Diff::Delete("    self"),
            Diff::Insert("counter"),
            Diff::Equal(".calls += 1;\n"),
            Diff::Delete("    }\n"),
            Diff::Insert("}\n\nimpl Counter {"),
            Diff::Equal("\n    fn reset(&mut self) {\n        self.total = 0;\n"),
            Diff::Insert("        self.calls = 0;\n"),
            Diff::Equal("    }\n}\n"),
        ],
    );
}

#[test]
fn a_changelog_with_a_new_section_on_top() {
    let old = "\
# Changelog

## 1.1.0

- Add `diff_minimal`.
- Fix a panic on empty input.

## 1.0.0

- First release.
";
    let new = "\
# Changelog

## 1.2.0

- Compare by lines, then words.
- Fix a panic on empty input when both texts are empty.

## 1.1.0

- Add `diff_minimal`.
- Fix a panic on empty input.

## 1.0.0

- First release.
";
    // The new section is one insertion that starts at its heading, although
    // it shares "## 1." and a whole line with the section after it.
    assert_eq!(
        diff(old, new),
        [
            Diff::Equal("# Changelog\n\n"),
            Diff::Insert(
                "## 1.2.0\n\n- Compare by lines, then words.\n\
                 - Fix a panic on empty input when both texts are empty.\n\n"
            ),
            Diff::Equal(
                "## 1.1.0\n\n- Add `diff_minimal`.\n- Fix a panic on empty input.\n\n\
                 ## 1.0.0\n\n- First release.\n"
            ),
        ],
    );
}

#[test]
fn a_table_with_changed_cells_and_a_new_row() {
    let old = "\
id,name,status
1,ada,active
2,grace,inactive
3,alan,active
4,edsger,inactive
";
    let new = "\
id,name,status
1,ada,inactive
2,grace,active
3,alan,active
5,barbara,active
4,edsger,active
";
    assert_eq!(
        diff(old, new),
        [
            Diff::Equal("id,name,status\n1,ada,"),
            Diff::Insert("in"),
            Diff::Equal("active\n2,grace,"),
            Diff::Delete("in"),
            Diff::Equal("active\n3,alan,active\n"),
            Diff::Insert("5,barbara,active\n"),
            Diff::Equal("4,edsger,"),
            Diff::Delete("in"),
            Diff::Equal("active\n"),
        ],
    );
}

#[test]
fn unchanged_lines_are_kept_when_a_third_of_a_long_text_is_rewritten() {
    // Enough changes that the texts are compared by lines first.
    let line =
        |i: usize| format!("line {i}: the quick brown fox jumps over the lazy dog, part {i}\n");
    let rewritten =
        |i: usize| format!("entry {i}: pack my box with five dozen liquor jugs, part {i}\n");
    let old: String = (0..400).map(line).collect();
    let new: String = (0..400)
        .map(|i| if i % 3 == 1 { rewritten(i) } else { line(i) })
        .collect();

    let edits = diff(&old, &new);
    let kept: Vec<&str> = edits
        .iter()
        .filter_map(|edit| match edit {
            Diff::Equal(text) => Some(*text),
            _ => None,
        })
        .collect();
    for i in (0..400).filter(|i| i % 3 != 1) {
        assert!(
            kept.iter().any(|text| text.contains(&line(i))),
            "line {i} is not kept whole"
        );
    }
    // Each rewritten line is one change, give or take what it shares with
    // its replacement: no change runs over an unchanged line.
    let changes = edits
        .iter()
        .filter(|edit| matches!(edit, Diff::Delete(_)))
        .count();
    assert!(
        (133..=2 * 133).contains(&changes),
        "{changes} deletions for 133 rewritten lines"
    );
}

#[test]
fn a_change_of_line_endings_is_a_carriage_return_per_line() {
    // Enough lines that the texts are compared by lines first, where the two
    // versions of a line count as the same line.
    let line = |i: usize| format!("    item {i} = lookup(table, key_{i});");
    let old: String = (0..2_000).map(|i| line(i) + "\n").collect();
    let new: String = (0..2_000).map(|i| line(i) + "\r\n").collect();

    let edits = diff(&old, &new);
    let inserted: Vec<&str> = edits
        .iter()
        .filter_map(|edit| match edit {
            Diff::Insert(text) => Some(*text),
            Diff::Equal(_) => None,
            Diff::Delete(text) => panic!("{text:?} deleted"),
        })
        .collect();
    assert_eq!(inserted.len(), 2_000);
    assert!(inserted.iter().all(|&text| text == "\r"));
}

#[test]
fn a_change_of_indentation_touches_only_the_indentation() {
    // Four spaces become a tab on every line, and one line really changes.
    let line = |i: usize, indent: &str| format!("{indent}item {i} = lookup(table, key_{i});\n");
    let old: String = (0..2_000).map(|i| line(i, "    ")).collect();
    let new: String = (0..2_000)
        .map(|i| line(i, "\t"))
        .collect::<String>()
        .replace("item 700 =", "item 700 +=");

    let edits = diff(&old, &new);
    let (mut spaces, mut tabs, mut others) = (0, 0, Vec::new());
    for edit in &edits {
        match edit {
            Diff::Equal(_) => {}
            Diff::Delete("    ") => spaces += 1,
            Diff::Insert("\t") => tabs += 1,
            other => others.push(*other),
        }
    }
    assert_eq!((spaces, tabs), (2_000, 2_000));
    assert_eq!(others, [Diff::Insert("+")]);
}

#[test]
fn a_table_with_a_value_flipped_on_every_row_is_diffed_row_by_row() {
    // Every line changes, and the two values are in both texts, so neither
    // lines nor words can be told apart by being new. The row numbers, which
    // occur once each, are what the comparison has to hold on to. At this
    // size the search of all the words at once finds its first split and
    // then runs out of work.
    let status = |i: usize, flipped: bool| {
        if i.is_multiple_of(3) != flipped {
            "open"
        } else {
            "closed"
        }
    };
    let table = |flipped: bool| -> String {
        (0..3_500)
            .map(|i| format!("{i},customer {},{}\n", i % 50, status(i, flipped)))
            .collect()
    };
    let (old, new) = (table(false), table(true));

    let edits = diff(&old, &new);
    let (mut deleted, mut inserted) = (Vec::new(), Vec::new());
    for edit in &edits {
        match edit {
            Diff::Equal(_) => {}
            Diff::Delete(text) => deleted.push(*text),
            Diff::Insert(text) => inserted.push(*text),
        }
    }
    let expected =
        |flipped: bool| -> Vec<&str> { (0..3_500).map(|i| status(i, flipped)).collect() };
    assert_eq!(deleted, expected(false));
    assert_eq!(inserted, expected(true));
}

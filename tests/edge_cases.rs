//! Small inputs at the edges of what a text can be.

use inkdiff::{Diff, diff};

#[test]
fn a_line_feed_at_the_end_of_the_text() {
    assert_eq!(
        diff("no newline at end", "no newline at end\n"),
        [Diff::Equal("no newline at end"), Diff::Insert("\n")],
    );
    assert_eq!(
        diff("line one\nline two\n", "line one\nline two"),
        [Diff::Equal("line one\nline two"), Diff::Delete("\n")],
    );
}

#[test]
fn blank_lines() {
    assert_eq!(
        diff("a\n\n\nb", "a\n\nb"),
        [Diff::Equal("a\n\n"), Diff::Delete("\n"), Diff::Equal("b")]
    );
}

#[test]
fn whitespace_only() {
    assert_eq!(diff("   ", ""), [Diff::Delete("   ")]);
    assert_eq!(
        diff("  indented", "indented"),
        [Diff::Delete("  "), Diff::Equal("indented")]
    );
    assert_eq!(
        diff("tab\tseparated", "tab    separated"),
        [
            Diff::Equal("tab"),
            Diff::Delete("\t"),
            Diff::Insert("    "),
            Diff::Equal("separated")
        ],
    );
}

#[test]
fn carriage_returns() {
    assert_eq!(
        diff("a\r\nb\r\n", "a\nb\n"),
        [
            Diff::Equal("a"),
            Diff::Delete("\r"),
            Diff::Equal("\nb"),
            Diff::Delete("\r"),
            Diff::Equal("\n")
        ],
    );
}

#[test]
fn a_byte_order_mark() {
    assert_eq!(
        diff("\u{feff}title\n", "title\n"),
        [Diff::Delete("\u{feff}"), Diff::Equal("title\n")]
    );
}

#[test]
fn nul_chars() {
    assert_eq!(diff("\0\0", "\0"), [Diff::Equal("\0"), Diff::Delete("\0")]);
}

#[test]
fn repeated_text_keeps_its_start() {
    assert_eq!(diff("x", "xx"), [Diff::Equal("x"), Diff::Insert("x")]);
    assert_eq!(diff("aaaa", "aa"), [Diff::Equal("aa"), Diff::Delete("aa")]);
    assert_eq!(
        diff("the the the", "the the"),
        [Diff::Equal("the the"), Diff::Delete(" the")]
    );
}

#[test]
fn a_change_of_case_is_a_change() {
    assert_eq!(
        diff("UPPER lower", "upper LOWER"),
        [Diff::Delete("UPPER lower"), Diff::Insert("upper LOWER")]
    );
}

#[test]
fn a_change_at_the_very_end() {
    assert_eq!(
        diff("1.0.0", "1.0.1"),
        [Diff::Equal("1.0."), Diff::Delete("0"), Diff::Insert("1")]
    );
}

#[test]
fn an_edit_can_separate_a_letter_from_its_combining_mark() {
    // Edits fall between chars, not between what a reader sees as letters:
    // "é" written as "e" followed by a combining accent is two chars.
    assert_eq!(
        diff("cafe\u{301} noir", "cafe noir"),
        [
            Diff::Equal("cafe"),
            Diff::Delete("\u{301}"),
            Diff::Equal(" noir")
        ],
    );
    // The two ways of writing "é" have nothing in common.
    assert_eq!(
        diff("e\u{301}", "\u{e9}"),
        [Diff::Delete("e\u{301}"), Diff::Insert("\u{e9}")]
    );
}

#[test]
fn an_edit_can_fall_inside_an_emoji_sequence() {
    // A family of three joined by zero-width joiners: only the last member
    // changes.
    assert_eq!(
        diff("👨\u{200d}👩\u{200d}👧", "👨\u{200d}👩\u{200d}👦"),
        [
            Diff::Equal("👨\u{200d}👩\u{200d}"),
            Diff::Delete("👧"),
            Diff::Insert("👦")
        ],
    );
}

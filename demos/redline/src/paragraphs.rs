//! Cuts a diff of two whole documents into the paragraphs a reader sees.
//!
//! A document here is plain text with one paragraph per line. A line that
//! starts with `#` is a heading, as in Markdown, and leading indentation
//! says how deep a paragraph is nested.

use inkdiff::Diff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Same,
    Changed,
    Inserted,
    Deleted,
}

/// Whether a paragraph begins on a new line in both versions. One that does
/// not carries on the paragraph before it in the other version: a line was
/// split in two, or two lines were joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Both,
    OldOnly,
    NewOnly,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Paragraph<'a> {
    /// The number of `#` a heading starts with, 0 for body text.
    pub heading: usize,
    /// Levels of indentation: four spaces or one tab each.
    pub depth: usize,
    pub kind: Kind,
    pub start: Start,
    /// The text, without its heading marks or indentation.
    pub runs: Vec<Diff<'a>>,
}

/// A line break ends a paragraph. Where several lines were replaced by
/// several others, the first of each side share a paragraph and so do the
/// last, which is where the text around them carries on; the lines between
/// stand alone, the deleted ones first.
pub fn paragraphs<'a>(edits: &[Diff<'a>]) -> Vec<Paragraph<'a>> {
    let mut out = Vec::new();
    let mut runs = Vec::new();
    let mut start = Start::Both;
    // Whether nothing of the current line of each version has been read yet.
    let (mut old_fresh, mut new_fresh) = (true, true);
    let mut edits = edits.iter().peekable();
    while let Some(&edit) = edits.next() {
        if let Diff::Equal(text) = edit {
            for (i, line) in text.split('\n').enumerate() {
                if i > 0 {
                    out.extend(paragraph(std::mem::take(&mut runs), start));
                    (start, old_fresh, new_fresh) = (Start::Both, true, true);
                }
                runs.push(Diff::Equal(line));
                old_fresh &= line.is_empty();
                new_fresh &= line.is_empty();
            }
            continue;
        }
        let (mut deleted, mut inserted) = (Vec::new(), Vec::new());
        let other = edits.next_if(|next| !matches!(next, Diff::Equal(_)));
        for change in std::iter::once(edit).chain(other.copied()) {
            match change {
                Diff::Delete(text) => deleted.extend(text.split('\n')),
                Diff::Insert(text) => inserted.extend(text.split('\n')),
                Diff::Equal(_) => {}
            }
        }
        runs.extend(deleted.first().map(|line| Diff::Delete(line)));
        runs.extend(inserted.first().map(|line| Diff::Insert(line)));
        old_fresh &= deleted.first().is_none_or(|line| line.is_empty());
        new_fresh &= inserted.first().is_none_or(|line| line.is_empty());
        if deleted.len() < 2 && inserted.len() < 2 {
            continue;
        }
        out.extend(paragraph(std::mem::take(&mut runs), start));
        for (lines, run) in [
            (&deleted, Diff::Delete as fn(_) -> _),
            (&inserted, Diff::Insert),
        ] {
            let between = lines
                .get(1..lines.len().saturating_sub(1))
                .unwrap_or_default();
            out.extend(
                between
                    .iter()
                    .filter_map(|line| paragraph(vec![run(line)], Start::Both)),
            );
        }
        old_fresh |= deleted.len() > 1;
        new_fresh |= inserted.len() > 1;
        start = match (old_fresh, new_fresh) {
            (true, false) => Start::OldOnly,
            (false, true) => Start::NewOnly,
            _ => Start::Both,
        };
        for (lines, run) in [
            (&deleted, Diff::Delete as fn(_) -> _),
            (&inserted, Diff::Insert),
        ] {
            runs.extend(
                lines
                    .last()
                    .filter(|_| lines.len() > 1)
                    .map(|line| run(line)),
            );
        }
        old_fresh &= deleted.len() < 2 || deleted.last().is_none_or(|line| line.is_empty());
        new_fresh &= inserted.len() < 2 || inserted.last().is_none_or(|line| line.is_empty());
    }
    out.extend(paragraph(runs, start));
    out
}

fn paragraph(mut runs: Vec<Diff<'_>>, start: Start) -> Option<Paragraph<'_>> {
    let in_new = |run: &Diff| !matches!(run, Diff::Delete(_));
    let in_old = |run: &Diff| !matches!(run, Diff::Insert(_));
    let (indent, heading) = if runs.iter().any(|run| in_new(run) && !text(run).is_empty()) {
        lead(runs.iter().filter(|run| in_new(run)))
    } else {
        lead(runs.iter().filter(|run| in_old(run)))
    };

    // Each version sheds its own marks: they can differ, as when a heading
    // moves down a level. A `#` after indentation is text, not a mark.
    // A version in which the paragraph does not begin a line has none to shed.
    let (mut old_shed, mut new_shed) = (start == Start::NewOnly, start == Start::OldOnly);
    let (mut old_indented, mut new_indented) = (false, false);
    runs.retain_mut(|run| {
        let (at_line_start, indented) = match run {
            Diff::Equal(_) => (!old_shed && !new_shed, old_indented || new_indented),
            Diff::Delete(_) => (!old_shed, old_indented),
            Diff::Insert(_) => (!new_shed, new_indented),
        };
        if at_line_start {
            let unindented = text(run).trim_start_matches([' ', '\t']);
            if unindented.len() < text(run).len() {
                old_indented |= in_old(run);
                new_indented |= in_new(run);
            }
            let hashes = if indented || unindented.len() < text(run).len() {
                ""
            } else {
                "#"
            };
            *run = with_text(
                run,
                unindented
                    .trim_start_matches(hashes)
                    .trim_start_matches(' '),
            );
        }
        if !text(run).is_empty() {
            old_shed |= in_old(run);
            new_shed |= in_new(run);
        }
        !text(run).is_empty()
    });
    if runs.iter().all(|run| text(run).trim().is_empty()) {
        return None;
    }

    let all = |wanted: fn(&Diff) -> bool| runs.iter().all(wanted);
    let kind = if all(|run| matches!(run, Diff::Insert(_))) {
        Kind::Inserted
    } else if all(|run| matches!(run, Diff::Delete(_))) {
        Kind::Deleted
    } else if all(|run| matches!(run, Diff::Equal(_))) && start == Start::Both {
        Kind::Same
    } else {
        Kind::Changed
    };
    Some(Paragraph {
        heading,
        depth: indent / 4,
        kind,
        start,
        runs,
    })
}

/// The columns of indentation, then the number of `#`, that a line starts with.
fn lead<'a>(runs: impl Iterator<Item = &'a Diff<'a>>) -> (usize, usize) {
    let (mut indent, mut hashes) = (0, 0);
    for c in runs.flat_map(|run| text(run).chars()) {
        match c {
            ' ' if hashes == 0 => indent += 1,
            '\t' if hashes == 0 => indent += 4,
            '#' if indent == 0 => hashes += 1,
            _ => break,
        }
    }
    (indent, hashes)
}

pub fn text<'a>(run: &Diff<'a>) -> &'a str {
    match *run {
        Diff::Equal(text) | Diff::Delete(text) | Diff::Insert(text) => text,
    }
}

fn with_text<'a>(run: &Diff<'_>, text: &'a str) -> Diff<'a> {
    match run {
        Diff::Equal(_) => Diff::Equal(text),
        Diff::Delete(_) => Diff::Delete(text),
        Diff::Insert(_) => Diff::Insert(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkdiff::Diff::{Delete, Equal, Insert};
    use inkdiff::diff;

    fn kinds(old: &str, new: &str) -> Vec<(Kind, String)> {
        paragraphs(&diff(old, new))
            .iter()
            .map(|p| (p.kind, p.runs.iter().map(text).collect()))
            .collect()
    }

    #[test]
    fn identical_documents_are_all_the_same() {
        let doc = "# One\nFirst.\n    Second.\n";
        let all = paragraphs(&diff(doc, doc));
        assert_eq!(all.len(), 3);
        assert!(all.iter().all(|p| p.kind == Kind::Same));
    }

    #[test]
    fn an_empty_document_has_no_paragraphs() {
        assert_eq!(paragraphs(&diff("", "")), []);
        assert_eq!(paragraphs(&diff("\n\n", "\n")), []);
    }

    #[test]
    fn a_paragraph_added_whole_stands_apart() {
        let old = "The first provision of the Act.\nThe last provision of the Act.\n";
        let new = "The first provision of the Act.\nA study on runway safety.\nThe last provision of the Act.\n";
        assert_eq!(
            kinds(old, new),
            [
                (Kind::Same, "The first provision of the Act.".to_string()),
                (Kind::Inserted, "A study on runway safety.".to_string()),
                (Kind::Same, "The last provision of the Act.".to_string()),
            ]
        );
    }

    #[test]
    fn a_paragraph_removed_whole_stands_apart() {
        let old = "The first provision of the Act.\nA study on runway safety.\nThe last provision of the Act.\n";
        let new = "The first provision of the Act.\nThe last provision of the Act.\n";
        assert_eq!(
            kinds(old, new)[1],
            (Kind::Deleted, "A study on runway safety.".to_string())
        );
    }

    #[test]
    fn a_reworded_paragraph_keeps_both_wordings() {
        let all = paragraphs(&[
            Equal("    Not later than "),
            Delete("1 year"),
            Insert("180 days"),
            Equal(" after enactment.\n"),
        ]);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].kind, Kind::Changed);
        assert_eq!(
            all[0].runs,
            [
                Equal("Not later than "),
                Delete("1 year"),
                Insert("180 days"),
                Equal(" after enactment.")
            ]
        );
    }

    #[test]
    fn headings_and_nesting_are_read_from_the_line_start() {
        let doc = "# TITLE I\n#### SEC. 101. Short title.\n(a) In general.\n    (1) First.\n\t\t(A) Deeper.\n";
        let shape: Vec<_> = paragraphs(&diff(doc, doc))
            .iter()
            .map(|p| (p.heading, p.depth, text(&p.runs[0])))
            .collect();
        assert_eq!(
            shape,
            [
                (1, 0, "TITLE I"),
                (4, 0, "SEC. 101. Short title."),
                (0, 0, "(a) In general."),
                (0, 1, "(1) First."),
                (0, 2, "(A) Deeper."),
            ]
        );
    }

    #[test]
    fn a_paragraph_only_moved_deeper_is_unchanged_text_at_its_new_depth() {
        let all = paragraphs(&[Insert("    "), Equal("(1) First.\n")]);
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].kind, all[0].depth), (Kind::Same, 1));
    }

    #[test]
    fn a_deleted_paragraph_keeps_the_depth_it_had() {
        let all = paragraphs(&[Equal("(a) Kept.\n"), Delete("        (A) Dropped.\n")]);
        assert_eq!((all[1].kind, all[1].depth), (Kind::Deleted, 2));
        assert_eq!(all[1].runs, [Delete("(A) Dropped.")]);
    }

    #[test]
    fn lines_replaced_by_others_pair_up_at_both_ends() {
        let all = paragraphs(&[
            Equal("#### SEC. 9. "),
            Delete("Debris.\n(a) Old study.\n(b) Old report"),
            Insert("Pilot program.\n(a) New grant.\n(b) New audit.\n(c) New report"),
            Equal(" to Congress.\n"),
        ]);
        let shape: Vec<_> = all
            .iter()
            .map(|p| (p.heading, p.kind, &p.runs[..]))
            .collect();
        assert_eq!(
            shape,
            [
                (
                    4,
                    Kind::Changed,
                    &[
                        Equal("SEC. 9. "),
                        Delete("Debris."),
                        Insert("Pilot program.")
                    ][..]
                ),
                (0, Kind::Deleted, &[Delete("(a) Old study.")][..]),
                (0, Kind::Inserted, &[Insert("(a) New grant.")][..]),
                (0, Kind::Inserted, &[Insert("(b) New audit.")][..]),
                (
                    0,
                    Kind::Changed,
                    &[
                        Delete("(b) Old report"),
                        Insert("(c) New report"),
                        Equal(" to Congress.")
                    ][..]
                ),
            ]
        );
    }

    #[test]
    fn each_version_sheds_its_own_heading_marks() {
        let all = paragraphs(&[
            Equal("##"),
            Delete(" SUBTITLE B\n"),
            Insert("## SEC. 635. Gatherings.\n"),
        ]);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].heading, 4);
        assert_eq!(
            all[0].runs,
            [Delete("SUBTITLE B"), Insert("SEC. 635. Gatherings.")]
        );
    }

    #[test]
    fn a_space_after_an_inserted_start_is_kept() {
        let all = paragraphs(&[Insert("    \u{201c}(3)"), Equal(" Duties.\n")]);
        assert_eq!(all[0].runs, [Insert("\u{201c}(3)"), Equal(" Duties.")]);
    }

    #[test]
    fn a_hash_inside_body_text_is_kept() {
        let all = paragraphs(&[Equal("    #1 priority.\n")]);
        assert_eq!(all[0].runs, [Equal("#1 priority.")]);
        let all = paragraphs(&[
            Equal("    "),
            Delete("foo bar"),
            Insert("#1 priority"),
            Equal("\n"),
        ]);
        assert_eq!(all[0].runs, [Delete("foo bar"), Insert("#1 priority")]);
    }

    #[test]
    fn a_line_split_in_two_is_one_paragraph_of_the_old_version() {
        let all = paragraphs(&[
            Equal("(a) First.\n("),
            Insert("b) Brand new.\n(c"),
            Equal(") Second.\n"),
        ]);
        let shape: Vec<_> = all.iter().map(|p| (p.kind, p.start, &p.runs[..])).collect();
        assert_eq!(
            shape,
            [
                (Kind::Same, Start::Both, &[Equal("(a) First.")][..]),
                (
                    Kind::Changed,
                    Start::Both,
                    &[Equal("("), Insert("b) Brand new.")][..]
                ),
                (
                    Kind::Changed,
                    Start::NewOnly,
                    &[Insert("(c"), Equal(") Second.")][..]
                ),
            ]
        );
    }

    #[test]
    fn two_lines_joined_into_one_are_a_change() {
        let all = paragraphs(&[
            Equal("First"),
            Delete("\n    "),
            Insert(" "),
            Equal("second.\n"),
        ]);
        let shape: Vec<_> = all.iter().map(|p| (p.kind, p.start, &p.runs[..])).collect();
        assert_eq!(
            shape,
            [
                (
                    Kind::Changed,
                    Start::Both,
                    &[Equal("First"), Insert(" ")][..]
                ),
                (Kind::Changed, Start::OldOnly, &[Equal("second.")][..]),
            ]
        );
    }

    /// Reads each version of the bill back from the paragraphs: every line
    /// of it, in order, with the paragraphs the other version cut in two
    /// put back together.
    #[test]
    fn each_version_of_the_bill_reads_back_line_for_line() {
        let old = include_str!("../data/hr3935-introduced.txt");
        let new = include_str!("../data/hr3935-engrossed.txt");
        let all = paragraphs(&diff(old, new));
        let versions = [
            (
                old,
                Kind::Inserted,
                Start::NewOnly,
                (|run| !matches!(run, Insert(_))) as fn(&Diff) -> bool,
            ),
            (new, Kind::Deleted, Start::OldOnly, |run| {
                !matches!(run, Delete(_))
            }),
        ];
        for (source, absent, carries_on, in_version) in versions {
            let mut lines: Vec<String> = Vec::new();
            for paragraph in all.iter().filter(|paragraph| paragraph.kind != absent) {
                let own: String = paragraph
                    .runs
                    .iter()
                    .filter(|run| in_version(run))
                    .map(text)
                    .collect();
                match lines.last_mut() {
                    Some(last) if paragraph.start == carries_on => last.push_str(&own),
                    _ => lines.push(own),
                }
            }
            let expected: Vec<&str> = source
                .lines()
                .map(|line| line.trim_start_matches(['#', ' ']))
                .collect();
            assert_eq!(lines.len(), expected.len());
            for (line, expected) in lines.iter().zip(expected) {
                assert_eq!(line, expected);
            }
        }
    }

    #[test]
    fn lines_that_hold_only_spaces_are_not_paragraphs() {
        let all = paragraphs(&[Equal("A\r\n\r\n   \nB\r\n")]);
        assert_eq!(all.len(), 2);
    }
}

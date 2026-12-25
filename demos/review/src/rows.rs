//! Turns the diff of two versions of a file into the rows of a review: lines
//! side by side, with the part of each line that changed marked.

use inkdiff::Diff;

/// A piece of a line, and whether it is in this version of the file only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span<'a> {
    pub changed: bool,
    pub text: &'a str,
}

pub type Line<'a> = Vec<Span<'a>>;

#[derive(Debug, PartialEq, Eq)]
pub enum Row<'a> {
    Same(&'a str),
    /// An old line and the new line that took its place.
    Changed {
        old: Line<'a>,
        new: Line<'a>,
        /// Nothing but spaces and tabs differs.
        spacing_only: bool,
    },
    Deleted(Line<'a>),
    Inserted(Line<'a>),
}

/// Lines that share text the diff left in place sit on the same row. Lines
/// between two such rows are paired in order, old with new.
pub fn rows<'a>(edits: &[Diff<'a>]) -> Vec<Row<'a>> {
    let (old, new, links) = lines(edits);
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let ends = std::iter::once((old.len(), new.len()));
    for (to_i, to_j) in links.into_iter().chain(ends) {
        while i < to_i || j < to_j {
            out.push(match (i < to_i, j < to_j) {
                (true, true) => changed(&old[i], &new[j], false),
                (true, false) => Row::Deleted(old[i].clone()),
                _ => Row::Inserted(new[j].clone()),
            });
            i += usize::from(i < to_i);
            j += usize::from(j < to_j);
        }
        if i < old.len() && j < new.len() {
            out.push(changed(&old[i], &new[j], true));
            i += 1;
            j += 1;
        }
    }
    out
}

fn changed<'a>(old: &Line<'a>, new: &Line<'a>, linked: bool) -> Row<'a> {
    let whole = |line: &Line<'a>| match line[..] {
        [] => Some(""),
        [
            Span {
                changed: false,
                text,
            },
        ] => Some(text),
        _ => None,
    };
    if let (Some(old), Some(new)) = (whole(old), whole(new))
        && old == new
    {
        return Row::Same(new);
    }
    let blank = |line: &Line| {
        line.iter()
            .all(|span| !span.changed || span.text.trim_matches([' ', '\t']).is_empty())
    };
    Row::Changed {
        old: old.clone(),
        new: new.clone(),
        spacing_only: linked
            && blank(old)
            && blank(new)
            && text_of(old)
                .split_whitespace()
                .eq(text_of(new).split_whitespace()),
    }
}

fn text_of(line: &Line) -> String {
    line.iter().map(|span| span.text).collect()
}

type Link = (usize, usize);

/// The lines of each version, and which old line each new line carries on.
fn lines<'a>(edits: &[Diff<'a>]) -> (Vec<Line<'a>>, Vec<Line<'a>>, Vec<Link>) {
    let (mut old, mut new) = (vec![Line::new()], vec![Line::new()]);
    let mut links: Vec<Link> = Vec::new();
    for &edit in edits {
        let (text, in_old, in_new) = match edit {
            Diff::Equal(text) => (text, true, true),
            Diff::Delete(text) => (text, true, false),
            Diff::Insert(text) => (text, false, true),
        };
        let pieces = text.split('\n').count();
        for (n, piece) in text.split('\n').enumerate() {
            if n > 0 {
                if in_old {
                    old.push(Line::new());
                }
                if in_new {
                    new.push(Line::new());
                }
            }
            let span = Span {
                changed: !(in_old && in_new),
                text: piece,
            };
            if in_old && !piece.is_empty() {
                old.last_mut().unwrap().push(span);
            }
            if in_new && !piece.is_empty() {
                new.last_mut().unwrap().push(span);
            }
            // A piece between two line breaks of the same edit is a whole
            // line of both versions, even when it is empty.
            let whole_line = n > 0 && n + 1 < pieces;
            let link = (old.len() - 1, new.len() - 1);
            let free = links
                .last()
                .is_none_or(|last| last.0 < link.0 && last.1 < link.1);
            if in_old && in_new && free && (whole_line || !piece.is_empty()) {
                links.push(link);
            }
        }
    }
    // A text that ends with a line break has no line after it.
    for lines in [&mut old, &mut new] {
        if lines.last().is_some_and(Vec::is_empty) {
            lines.pop();
        }
    }
    links.retain(|link| link.0 < old.len() && link.1 < new.len());
    (old, new, links)
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkdiff::Diff::{Delete, Equal, Insert};
    use inkdiff::diff;

    fn kept(text: &str) -> Span<'_> {
        Span {
            changed: false,
            text,
        }
    }
    fn edited(text: &str) -> Span<'_> {
        Span {
            changed: true,
            text,
        }
    }

    #[test]
    fn identical_files_are_all_the_same() {
        let text = "fn main() {\n\n    run();\n}\n";
        assert_eq!(
            rows(&diff(text, text)),
            [
                Row::Same("fn main() {"),
                Row::Same(""),
                Row::Same("    run();"),
                Row::Same("}")
            ]
        );
    }

    #[test]
    fn empty_files_have_no_rows() {
        assert_eq!(rows(&[]), []);
        assert_eq!(rows(&[Insert("a\n")]), [Row::Inserted(vec![edited("a")])]);
        assert_eq!(rows(&[Delete("a\n")]), [Row::Deleted(vec![edited("a")])]);
    }

    #[test]
    fn an_edit_inside_a_line_pairs_the_two_lines() {
        let edits = [
            Equal("a\nlet x = "),
            Delete("1"),
            Insert("2"),
            Equal(";\nb\n"),
        ];
        assert_eq!(
            rows(&edits),
            [
                Row::Same("a"),
                Row::Changed {
                    old: vec![kept("let x = "), edited("1"), kept(";")],
                    new: vec![kept("let x = "), edited("2"), kept(";")],
                    spacing_only: false,
                },
                Row::Same("b"),
            ]
        );
    }

    #[test]
    fn whole_lines_added_or_removed_stand_alone() {
        let edits = [
            Equal("a\n"),
            Insert("b\nc\n"),
            Equal("d\n"),
            Delete("e\n"),
            Equal("f\n"),
        ];
        assert_eq!(
            rows(&edits),
            [
                Row::Same("a"),
                Row::Inserted(vec![edited("b")]),
                Row::Inserted(vec![edited("c")]),
                Row::Same("d"),
                Row::Deleted(vec![edited("e")]),
                Row::Same("f"),
            ]
        );
    }

    #[test]
    fn a_line_moved_deeper_is_a_spacing_change() {
        let edits = [
            Equal("if ok {\n"),
            Insert("    "),
            Equal("run();\n"),
            Insert("}\n"),
        ];
        assert_eq!(
            rows(&edits),
            [
                Row::Same("if ok {"),
                Row::Changed {
                    old: vec![kept("run();")],
                    new: vec![edited("    "), kept("run();")],
                    spacing_only: true,
                },
                Row::Inserted(vec![edited("}")]),
            ]
        );
    }

    #[test]
    fn replaced_lines_are_paired_in_order() {
        let edits = [
            Equal("a\n"),
            Delete("one\ntwo\nthree\n"),
            Insert("uno\ndos\n"),
            Equal("b\n"),
        ];
        assert_eq!(
            rows(&edits),
            [
                Row::Same("a"),
                Row::Changed {
                    old: vec![edited("one")],
                    new: vec![edited("uno")],
                    spacing_only: false
                },
                Row::Changed {
                    old: vec![edited("two")],
                    new: vec![edited("dos")],
                    spacing_only: false
                },
                Row::Deleted(vec![edited("three")]),
                Row::Same("b"),
            ]
        );
    }

    #[test]
    fn two_lines_joined_into_one_keep_the_first_pairing() {
        let edits = [Equal("first"), Delete("\n"), Insert(" "), Equal("second\n")];
        assert_eq!(
            rows(&edits),
            [
                Row::Changed {
                    old: vec![kept("first")],
                    new: vec![kept("first"), edited(" "), kept("second")],
                    spacing_only: false,
                },
                Row::Deleted(vec![kept("second")]),
            ]
        );
    }

    #[test]
    fn a_missing_final_line_break_adds_no_row() {
        assert_eq!(rows(&[Equal("a"), Delete("\n")]), [Row::Same("a")]);
        assert_eq!(rows(&[Equal("a\nb")]), [Row::Same("a"), Row::Same("b")]);
    }

    #[test]
    fn every_line_of_both_versions_is_on_one_row() {
        let old = "alpha\nbeta gamma\n\ndelta\nepsilon\n";
        let new = "alpha\n\nbeta  gamma\nzeta\ndelta eta\n";
        let (mut old_lines, mut new_lines) = (Vec::new(), Vec::new());
        for row in rows(&diff(old, new)) {
            match row {
                Row::Same(text) => {
                    old_lines.push(text.to_string());
                    new_lines.push(text.to_string());
                }
                Row::Changed { old, new, .. } => {
                    old_lines.push(text_of(&old));
                    new_lines.push(text_of(&new));
                }
                Row::Deleted(line) => old_lines.push(text_of(&line)),
                Row::Inserted(line) => new_lines.push(text_of(&line)),
            }
        }
        assert_eq!(old_lines, old.lines().collect::<Vec<_>>());
        assert_eq!(new_lines, new.lines().collect::<Vec<_>>());
    }
}

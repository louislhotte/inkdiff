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
    /// A line that reads the same in both versions.
    Same(Line<'a>),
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

/// Lines that share text the diff left in place, or the line break that ends
/// them, sit on the same row. Lines between two such rows are paired in
/// order, old with new.
pub fn rows<'a>(edits: &[Diff<'a>]) -> Vec<Row<'a>> {
    let (old, new, links) = lines(edits);
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let ends = std::iter::once((old.len(), new.len()));
    for (to_i, to_j) in links.into_iter().chain(ends) {
        while i < to_i || j < to_j {
            out.push(match (i < to_i, j < to_j) {
                (true, true) => pair(&old[i], &new[j], false),
                (true, false) => Row::Deleted(old[i].clone()),
                _ => Row::Inserted(new[j].clone()),
            });
            i += usize::from(i < to_i);
            j += usize::from(j < to_j);
        }
        if i < old.len() && j < new.len() {
            out.push(pair(&old[i], &new[j], true));
            i += 1;
            j += 1;
        }
    }
    out
}

fn pair<'a>(old: &Line<'a>, new: &Line<'a>, linked: bool) -> Row<'a> {
    let untouched = |line: &Line| line.iter().all(|span| !span.changed);
    if untouched(old) && untouched(new) && text_of(old) == text_of(new) {
        return Row::Same(new.clone());
    }
    let spaces = |c: &char| matches!(c, ' ' | '\t');
    let blank = |line: &Line| {
        line.iter()
            .all(|span| !span.changed || span.text.chars().all(|c| spaces(&c)))
    };
    let unspaced = |line: &Line| {
        text_of(line)
            .chars()
            .filter(|c| !spaces(c))
            .collect::<String>()
    };
    Row::Changed {
        old: old.clone(),
        new: new.clone(),
        spacing_only: linked && blank(old) && blank(new) && unspaced(old) == unspaced(new),
    }
}

pub fn text_of(line: &Line) -> String {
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
        for (n, piece) in text.split('\n').enumerate() {
            let mut link = |old: &[Line], new: &[Line]| {
                let link = (old.len() - 1, new.len() - 1);
                if links
                    .last()
                    .is_none_or(|last| last.0 < link.0 && last.1 < link.1)
                {
                    links.push(link);
                }
            };
            if n > 0 {
                // Two lines that end at the same line break belong together.
                if in_old && in_new {
                    link(&old, &new);
                }
                if in_old {
                    old.push(Line::new());
                }
                if in_new {
                    new.push(Line::new());
                }
            }
            if piece.is_empty() {
                continue;
            }
            let span = Span {
                changed: !(in_old && in_new),
                text: piece,
            };
            if in_old {
                old.last_mut().unwrap().push(span);
            }
            if in_new {
                new.last_mut().unwrap().push(span);
            }
            if in_old && in_new {
                link(&old, &new);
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

    fn same(text: &str) -> Row<'_> {
        Row::Same(if text.is_empty() {
            vec![]
        } else {
            vec![kept(text)]
        })
    }

    #[test]
    fn identical_files_are_all_the_same() {
        let text = "fn main() {\n\n    run();\n}\n";
        assert_eq!(
            rows(&diff(text, text)),
            [same("fn main() {"), same(""), same("    run();"), same("}")]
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
                same("a"),
                Row::Changed {
                    old: vec![kept("let x = "), edited("1"), kept(";")],
                    new: vec![kept("let x = "), edited("2"), kept(";")],
                    spacing_only: false,
                },
                same("b"),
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
                same("a"),
                Row::Inserted(vec![edited("b")]),
                Row::Inserted(vec![edited("c")]),
                same("d"),
                Row::Deleted(vec![edited("e")]),
                same("f"),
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
                same("if ok {"),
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
                same("a"),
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
                same("b"),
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
    fn a_line_in_several_kept_pieces_is_still_the_same() {
        let edits = [
            Equal("a\n    Other"),
            Insert(" = 2,\n    Last"),
            Equal(",\n}\n"),
        ];
        assert_eq!(
            rows(&edits),
            [
                same("a"),
                Row::Changed {
                    old: vec![kept("    Other"), kept(",")],
                    new: vec![kept("    Other"), edited(" = 2,")],
                    spacing_only: false,
                },
                Row::Inserted(vec![edited("    Last"), kept(",")]),
                same("}"),
            ]
        );
        assert_eq!(rows(&[Equal("x = "), Insert("\n"), Equal("1\n")]).len(), 2);
        assert_eq!(
            rows(&[
                Equal("a"),
                Insert("b\nc"),
                Equal("\nd"),
                Delete("e"),
                Equal("f\n")
            ])[1],
            Row::Inserted(vec![edited("c")])
        );
    }

    #[test]
    fn a_blank_line_between_two_added_lines_stays_put() {
        let edits = [
            Equal("alpha\n"),
            Insert("beta\n"),
            Equal("\n"),
            Insert("gamma\n"),
            Equal("omega\n"),
        ];
        assert_eq!(
            rows(&edits),
            [
                same("alpha"),
                Row::Inserted(vec![edited("beta")]),
                same(""),
                Row::Inserted(vec![edited("gamma")]),
                same("omega")
            ]
        );
    }

    #[test]
    fn a_carriage_return_is_not_spacing() {
        let edits = [Equal("ab"), Delete("\r"), Equal("\n")];
        let [Row::Changed { spacing_only, .. }] = &rows(&edits)[..] else {
            panic!("one changed row expected");
        };
        assert!(!spacing_only);
    }

    #[test]
    fn a_missing_final_line_break_adds_no_row() {
        assert_eq!(rows(&[Equal("a"), Delete("\n")]), [same("a")]);
        assert_eq!(rows(&[Equal("a\nb")]), [same("a"), same("b")]);
    }

    #[test]
    fn every_line_of_both_versions_is_on_one_row() {
        let old = "alpha\nbeta gamma\n\ndelta\nepsilon\n";
        let new = "alpha\n\nbeta  gamma\nzeta\ndelta eta\n";
        let (mut old_lines, mut new_lines) = (Vec::new(), Vec::new());
        for row in rows(&diff(old, new)) {
            match row {
                Row::Same(line) => {
                    old_lines.push(text_of(&line));
                    new_lines.push(text_of(&line));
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

//! All the text a file ever held, in one sequence.
//!
//! Each piece knows the revision that wrote it and the revision that removed
//! it, if any. The pieces alive at a revision, read in order, are the file as
//! it was then; so one weave holds every revision and says, for each passage
//! of each, when it was written.

use inkdiff::Diff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece<'a> {
    /// The revision that wrote this text.
    pub born: usize,
    /// The revision that removed it.
    pub died: Option<usize>,
    pub text: &'a str,
}

#[derive(Default)]
pub struct Weave<'a> {
    pub pieces: Vec<Piece<'a>>,
    revisions: usize,
}

impl<'a> Weave<'a> {
    /// Adds a revision, given the edits that turn the one before into it.
    /// For the first revision that is one insertion of the whole text.
    pub fn push(&mut self, edits: &[Diff<'a>]) {
        let revision = self.revisions;
        self.revisions += 1;
        let mut woven = Vec::with_capacity(self.pieces.len() + 2 * edits.len());
        let mut before = std::mem::take(&mut self.pieces).into_iter();
        // What is left of a piece that an edit ended inside of.
        let mut rest: Option<Piece<'a>> = None;
        for &edit in edits {
            let (mut len, died) = match edit {
                Diff::Insert(text) => {
                    woven.push(Piece {
                        born: revision,
                        died: None,
                        text,
                    });
                    continue;
                }
                Diff::Equal(text) => (text.len(), None),
                Diff::Delete(text) => (text.len(), Some(revision)),
            };
            while len > 0 {
                let piece = rest.take().or_else(|| {
                    // Text removed earlier keeps its place and is passed over.
                    before.by_ref().find(|piece| {
                        if piece.died.is_some() {
                            woven.push(*piece);
                        }
                        piece.died.is_none()
                    })
                });
                let Some(piece) = piece else {
                    panic!("the edits cover more text than the revision before held");
                };
                let (head, tail) = piece.text.split_at(len.min(piece.text.len()));
                woven.push(Piece {
                    died,
                    text: head,
                    ..piece
                });
                rest = (!tail.is_empty()).then_some(Piece {
                    text: tail,
                    ..piece
                });
                len -= head.len();
            }
        }
        woven.extend(rest);
        woven.extend(before);
        self.pieces = woven;
    }

    #[cfg(test)]
    fn text_at(&self, revision: usize) -> String {
        let alive = |piece: &&Piece| {
            piece.born <= revision && piece.died.is_none_or(|died| died > revision)
        };
        self.pieces
            .iter()
            .filter(alive)
            .map(|piece| piece.text)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkdiff::diff;

    fn weave<'a>(revisions: &[&'a str]) -> Weave<'a> {
        let mut weave = Weave::default();
        let mut before = "";
        for &text in revisions {
            weave.push(&diff(before, text));
            before = text;
        }
        weave
    }

    #[test]
    fn every_revision_can_be_read_back() {
        let revisions = [
            "Readability counts.\n",
            "Beautiful is better than ugly.\nReadability counts.\n",
            "Beautiful is better than ugly.\nExplicit is better than implicit.\nReadability counts a lot.\n",
            "",
            "Explicit is better than implicit.\nNow is better than never.\n",
            "Explicit is better than implicit.\nNow is better than never.\n",
            "Simple is better than complex. Now is better than never.\nÉlégance ✨ matters.\n",
        ];
        let weave = weave(&revisions);
        for (revision, text) in revisions.iter().enumerate() {
            assert_eq!(weave.text_at(revision), *text, "revision {revision}");
        }
    }

    #[test]
    fn text_is_dated_by_the_revision_that_wrote_it() {
        let weave = weave(&["one\nthree\n", "one\ntwo\nthree\n", "one\ntwo\n"]);
        assert_eq!(
            weave.pieces,
            [
                Piece {
                    born: 0,
                    died: None,
                    text: "one\n"
                },
                Piece {
                    born: 1,
                    died: None,
                    text: "two\n"
                },
                Piece {
                    born: 0,
                    died: Some(2),
                    text: "three\n"
                },
            ]
        );
    }

    #[test]
    fn text_written_where_other_text_was_removed_comes_after_it() {
        let weave = weave(&["a b c", "a x c", "a y c"]);
        let shape: Vec<_> = weave
            .pieces
            .iter()
            .map(|p| (p.text, p.born, p.died))
            .collect();
        assert_eq!(
            shape,
            [
                ("a ", 0, None),
                ("b", 0, Some(1)),
                ("x", 1, Some(2)),
                ("y", 2, None),
                (" c", 0, None)
            ]
        );
    }

    #[test]
    fn a_weave_of_nothing_is_empty() {
        assert!(weave(&[]).pieces.is_empty());
        assert!(weave(&["", ""]).pieces.is_empty());
    }
}

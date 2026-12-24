//! Myers' O(ND) difference algorithm with the middle-snake refinement.
//!
//! E. Myers, "An O(ND) Difference Algorithm and Its Variations", 1986. The
//! search follows diff-match-patch's `diff_bisect`: walk a forward path from
//! the start and a reverse path from the end, one edit at a time, until they
//! meet; split both inputs there and solve each half the same way.

/// What a run of symbols is: kept, removed or added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Equal,
    Delete,
    Insert,
}

/// Calls `emit` with the runs of a shortest edit script that turns `old` into
/// `new`, in order. Run lengths count symbols and are never zero. A change
/// may come as several runs, with deletions and insertions in either order.
pub(crate) fn diff<T: Eq>(old: &[T], new: &[T], emit: &mut impl FnMut(Op, usize)) {
    let unlimited = diff_within(old, new, usize::MAX, emit);
    debug_assert_eq!(unlimited, Ok(()));
}

/// The search was abandoned because the inputs are too different.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TooFar;

/// Like [`diff`], but gives up, having emitted nothing, if the forward and
/// reverse paths of the first search have not met after `max_d` edits each.
/// That is roughly when a shortest script has more than `2 * max_d` edits.
pub(crate) fn diff_within<T: Eq>(
    old: &[T],
    new: &[T],
    max_d: usize,
    emit: &mut impl FnMut(Op, usize),
) -> Result<(), TooFar> {
    let mut frontiers = Frontiers::new(old.len() + new.len());
    recurse(old, new, &mut frontiers, max_d, emit)
}

/// The furthest point reached on each diagonal by the forward and the reverse
/// search. Allocated once and shared by every sub-problem.
struct Frontiers {
    forward: Vec<isize>,
    reverse: Vec<isize>,
}

impl Frontiers {
    /// Room for inputs whose lengths add up to `total`.
    fn new(total: usize) -> Self {
        // Diagonals -max_d - 1 ..= max_d + 1, where max_d = ceil(total / 2).
        let len = total + 4;
        Frontiers {
            forward: vec![0; len],
            reverse: vec![0; len],
        }
    }
}

fn recurse<T: Eq>(
    old: &[T],
    new: &[T],
    frontiers: &mut Frontiers,
    max_d: usize,
    emit: &mut impl FnMut(Op, usize),
) -> Result<(), TooFar> {
    let prefix = common_prefix_len(old, new);
    let (old, new) = (&old[prefix..], &new[prefix..]);
    let suffix = common_suffix_len(old, new);
    let (old, new) = (&old[..old.len() - suffix], &new[..new.len() - suffix]);

    // Search before emitting anything, so that giving up emits nothing.
    let inside = find_inside(old, new);
    let split = if old.len() <= 1 || new.len() <= 1 || inside.is_some() {
        None
    } else {
        bisect(old, new, frontiers, max_d)?
    };

    if prefix > 0 {
        emit(Op::Equal, prefix);
    }
    if let Some((at, extra)) = inside {
        // One input is inside the other: only the text around it changed.
        let (long, short) = if extra == Op::Delete {
            (old, new)
        } else {
            (new, old)
        };
        let after = long.len() - at - short.len();
        if at > 0 {
            emit(extra, at);
        }
        emit(Op::Equal, short.len());
        if after > 0 {
            emit(extra, after);
        }
    } else if let Some((x, y)) = split {
        // The halves need at most half the edits each: no limit for them.
        recurse(&old[..x], &new[..y], frontiers, usize::MAX, emit)?;
        recurse(&old[x..], &new[y..], frontiers, usize::MAX, emit)?;
    } else {
        // An empty input, a single symbol that is not in the other input, or
        // nothing in common.
        if !old.is_empty() {
            emit(Op::Delete, old.len());
        }
        if !new.is_empty() {
            emit(Op::Insert, new.len());
        }
    }
    if suffix > 0 {
        emit(Op::Equal, suffix);
    }
    Ok(())
}

/// Looks for the shorter input inside the longer one. Returns where it starts
/// there, and what the rest of the longer input is: deleted if that is `old`,
/// inserted if it is `new`.
fn find_inside<T: Eq>(old: &[T], new: &[T]) -> Option<(usize, Op)> {
    if old.len() > new.len() {
        find(old, new).map(|at| (at, Op::Delete))
    } else {
        find(new, old).map(|at| (at, Op::Insert))
    }
}

/// The position of the first occurrence of `needle` in `haystack`.
///
/// This is a plain search with a cap on the work it does, so that inputs full
/// of near-misses cannot make it quadratic. Past the cap it gives up and
/// returns `None` even if there is an occurrence: callers only use it to take
/// a shortcut.
fn find<T: Eq>(haystack: &[T], needle: &[T]) -> Option<usize> {
    let (first, rest) = needle.split_first()?;
    let mut budget = 2 * haystack.len();
    for at in 0..=haystack.len().checked_sub(needle.len())? {
        if haystack[at] != *first {
            continue;
        }
        let matched = common_prefix_len(&haystack[at + 1..at + needle.len()], rest);
        if matched == rest.len() {
            return Some(at);
        }
        budget = budget.checked_sub(matched + 1)?;
    }
    None
}

/// Finds a point `(x, y)` on a shortest edit path from `(0, 0)` to
/// `(old.len(), new.len())`, so that the path can be split there. Returns
/// `None` when the inputs have nothing in common, and `TooFar` when the two
/// searches have not met after `limit` edits each.
///
/// Both inputs must be non-empty and share no prefix or suffix.
fn bisect<T: Eq>(
    old: &[T],
    new: &[T],
    frontiers: &mut Frontiers,
    limit: usize,
) -> Result<Option<(usize, usize)>, TooFar> {
    let n = old.len() as isize;
    let m = new.len() as isize;
    let max_d = (n + m + 1) / 2;
    // Index of diagonal `k` (x - y for the forward search) in a frontier.
    let at = |k: isize| (max_d + 1 + k) as usize;
    let forward = &mut frontiers.forward;
    let reverse = &mut frontiers.reverse;

    // A frontier holds -1 on diagonals the search has not reached. Earlier
    // sub-problems leave stale values behind, so the diagonals are reset as
    // the search widens instead of all at once: that keeps a search that
    // ends after few edits cheap however long the inputs are.
    for frontier in [&mut *forward, &mut *reverse] {
        frontier[at(-1)] = -1;
        frontier[at(0)] = -1;
        frontier[at(1)] = 0;
    }

    let delta = n - m;
    // The two searches cover the same diagonals shifted by `delta`. When it is
    // odd they can only meet during a forward step, otherwise during a
    // reverse step.
    let front = delta % 2 != 0;
    // How far each end of the diagonal range has been trimmed after the
    // search ran off the edge of the grid there.
    let (mut k1_start, mut k1_end, mut k2_start, mut k2_end) = (0, 0, 0, 0);

    for d in 0..max_d {
        if d as usize > limit {
            return Err(TooFar);
        }
        if d > 0 {
            for frontier in [&mut *forward, &mut *reverse] {
                frontier[at(-d - 1)] = -1;
                frontier[at(d + 1)] = -1;
            }
        }

        // Extend the forward path by one edit.
        let mut k1 = -d + k1_start;
        while k1 <= d - k1_end {
            let mut x1 = if k1 == -d || (k1 != d && forward[at(k1 - 1)] < forward[at(k1 + 1)]) {
                forward[at(k1 + 1)]
            } else {
                forward[at(k1 - 1)] + 1
            };
            let mut y1 = x1 - k1;
            if (0..n).contains(&x1) && (0..m).contains(&y1) && old[x1 as usize] == new[y1 as usize]
            {
                let snake = common_prefix_len(&old[x1 as usize..], &new[y1 as usize..]) as isize;
                x1 += snake;
                y1 += snake;
            }
            forward[at(k1)] = x1;
            if x1 > n {
                k1_end += 2;
            } else if y1 > m {
                k1_start += 2;
            } else if front {
                let k2 = delta - k1;
                if k2.abs() <= d + 1 && reverse[at(k2)] != -1 {
                    // Mirror the reverse x onto the forward coordinates.
                    let x2 = n - reverse[at(k2)];
                    if x1 >= x2 {
                        return Ok(Some((x1 as usize, y1 as usize)));
                    }
                }
            }
            k1 += 2;
        }

        // Extend the reverse path by one edit.
        let mut k2 = -d + k2_start;
        while k2 <= d - k2_end {
            let mut x2 = if k2 == -d || (k2 != d && reverse[at(k2 - 1)] < reverse[at(k2 + 1)]) {
                reverse[at(k2 + 1)]
            } else {
                reverse[at(k2 - 1)] + 1
            };
            let mut y2 = x2 - k2;
            if (0..n).contains(&x2)
                && (0..m).contains(&y2)
                && old[(n - x2 - 1) as usize] == new[(m - y2 - 1) as usize]
            {
                let snake = common_suffix_len(&old[..(n - x2) as usize], &new[..(m - y2) as usize])
                    as isize;
                x2 += snake;
                y2 += snake;
            }
            reverse[at(k2)] = x2;
            if x2 > n {
                k2_end += 2;
            } else if y2 > m {
                k2_start += 2;
            } else if !front {
                let k1 = delta - k2;
                if k1.abs() <= d + 1 && forward[at(k1)] != -1 {
                    let x1 = forward[at(k1)];
                    let y1 = x1 - k1;
                    if x1 >= n - x2 {
                        return Ok(Some((x1 as usize, y1 as usize)));
                    }
                }
            }
            k2 += 2;
        }
    }
    Ok(None)
}

/// Symbols compared one by one before switching to whole chunks. Inside the
/// search most snakes are shorter than this.
const SCALAR_RUN: usize = 8;

/// Chunk sizes for comparing long runs, coarse then fine. Slices of byte-like
/// symbols compare with a single `memcmp`.
const CHUNKS: [usize; 2] = [256, 16];

/// The number of symbols in the longest prefix shared by `a` and `b`.
pub(crate) fn common_prefix_len<T: Eq>(a: &[T], b: &[T]) -> usize {
    let mut len = a
        .iter()
        .zip(b)
        .take(SCALAR_RUN)
        .take_while(|(x, y)| x == y)
        .count();
    if len < SCALAR_RUN {
        return len;
    }
    for chunk in CHUNKS {
        let (a, b) = (a[len..].chunks_exact(chunk), b[len..].chunks_exact(chunk));
        len += chunk * a.zip(b).take_while(|(x, y)| x == y).count();
    }
    len + a[len..]
        .iter()
        .zip(&b[len..])
        .take_while(|(x, y)| x == y)
        .count()
}

/// The number of symbols in the longest suffix shared by `a` and `b`.
pub(crate) fn common_suffix_len<T: Eq>(a: &[T], b: &[T]) -> usize {
    let mut len = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(SCALAR_RUN)
        .take_while(|(x, y)| x == y)
        .count();
    if len < SCALAR_RUN {
        return len;
    }
    for chunk in CHUNKS {
        let (a, b) = (
            a[..a.len() - len].rchunks_exact(chunk),
            b[..b.len() - len].rchunks_exact(chunk),
        );
        len += chunk * a.zip(b).take_while(|(x, y)| x == y).count();
    }
    let (a, b) = (&a[..a.len() - len], &b[..b.len() - len]);
    len + a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(old: &str, new: &str) -> Vec<(Op, usize)> {
        let mut runs = Vec::new();
        diff(old.as_bytes(), new.as_bytes(), &mut |op, len| {
            runs.push((op, len))
        });
        runs
    }

    #[test]
    fn common_prefix_and_suffix_lengths_at_every_chunk_boundary() {
        // A difference at each position of a text longer than the largest chunk.
        let a: Vec<u8> = (0..700).map(|i| (i % 251) as u8).collect();
        for at in 0..a.len() {
            let mut b = a.clone();
            b[at] ^= 1;
            assert_eq!(common_prefix_len(&a, &b), at);
            assert_eq!(common_suffix_len(&a, &b), a.len() - at - 1);
            // Inputs of different lengths: one ends where the other goes on.
            assert_eq!(common_prefix_len(&a[..at], &a), at);
            assert_eq!(common_suffix_len(&a[at..], &a), a.len() - at);
        }
        assert_eq!(common_prefix_len(&a, &a), a.len());
        assert_eq!(common_suffix_len(&a, &a), a.len());
    }

    #[test]
    fn find_locates_the_first_occurrence() {
        assert_eq!(find(b"abcabc", b"abc"), Some(0));
        assert_eq!(find(b"xabcabc", b"abc"), Some(1));
        assert_eq!(find(b"xxabc", b"abc"), Some(2));
        assert_eq!(find(b"abc", b"abc"), Some(0));
        assert_eq!(find(b"abc", b"c"), Some(2));
        assert_eq!(find(b"abc", b"d"), None);
        assert_eq!(find(b"ab", b"abc"), None);
        assert_eq!(find(b"abc", b""), None);
    }

    #[test]
    fn find_gives_up_on_too_many_near_misses() {
        // Every position matches 99 symbols and fails on the last one.
        let haystack = [b'a'; 10_000];
        let mut needle = [b'a'; 100];
        needle[99] = b'b';
        assert_eq!(find(&haystack, &needle), None);
        // The occurrence at the very end is past the cap.
        let mut haystack = haystack.to_vec();
        haystack.push(b'b');
        assert_eq!(find(&haystack, &needle), None);
        // An early one is found.
        haystack[99] = b'b';
        assert_eq!(find(&haystack, &needle), Some(0));
    }

    #[test]
    fn one_input_inside_the_other() {
        assert_eq!(
            script("abc", "xxabcyy"),
            [(Op::Insert, 2), (Op::Equal, 3), (Op::Insert, 2)]
        );
        assert_eq!(
            script("xxabcyy", "abc"),
            [(Op::Delete, 2), (Op::Equal, 3), (Op::Delete, 2)]
        );
        // The first occurrence is the one kept.
        assert_eq!(
            script("ab", "xabyabz"),
            [(Op::Insert, 1), (Op::Equal, 2), (Op::Insert, 4)]
        );
    }

    #[test]
    fn a_single_symbol_not_in_the_other_input() {
        assert_eq!(script("x", "abc"), [(Op::Delete, 1), (Op::Insert, 3)]);
        assert_eq!(script("abc", "x"), [(Op::Delete, 3), (Op::Insert, 1)]);
    }

    #[test]
    fn a_limited_search_gives_up_without_emitting() {
        let (old, new) = (b"a1b2c3d4e5f6", b"a.b.c.d.e.f.");
        let attempt = |max_d| {
            let mut runs = Vec::new();
            let result = diff_within(old, new, max_d, &mut |op, len| runs.push((op, len)));
            (result, runs.len())
        };
        // Twelve edits: the two paths meet after six each.
        assert_eq!(attempt(5), (Err(TooFar), 0));
        assert_eq!(attempt(6).0, Ok(()));
        assert_eq!(attempt(usize::MAX).1, attempt(6).1);
    }

    #[test]
    fn bisect_splits_in_the_middle() {
        // diff-match-patch's testDiffBisect.
        assert_eq!(
            script("cat", "map"),
            [
                (Op::Delete, 1),
                (Op::Insert, 1),
                (Op::Equal, 1),
                (Op::Delete, 1),
                (Op::Insert, 1)
            ],
        );
    }

    #[test]
    fn nothing_in_common() {
        assert_eq!(script("abc", "xyz"), [(Op::Delete, 3), (Op::Insert, 3)]);
    }

    #[test]
    fn trivial_inputs() {
        assert_eq!(script("", ""), []);
        assert_eq!(script("abc", "abc"), [(Op::Equal, 3)]);
        assert_eq!(script("", "abc"), [(Op::Insert, 3)]);
        assert_eq!(script("abc", ""), [(Op::Delete, 3)]);
    }

    #[test]
    fn several_separate_edits() {
        assert_eq!(
            script("abcXdefYghi", "abcdefZghi"),
            [
                (Op::Equal, 3),
                (Op::Delete, 1),
                (Op::Equal, 3),
                (Op::Insert, 1),
                (Op::Delete, 1),
                (Op::Equal, 3)
            ],
        );
    }
}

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

/// The search was abandoned because the inputs are too different.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TooFar;

/// Calls `emit` with the runs of an edit script that turns `old` into `new`,
/// in order. Run lengths count symbols and are never zero. A change may come
/// as several runs, with deletions and insertions in either order.
///
/// The script is a shortest one unless a limit is reached:
///
/// - `max_d`: gives up, having emitted nothing, if the forward and reverse
///   paths of the first search have not met after `max_d` edits each. That is
///   roughly when a shortest script has more than `2 * max_d` edits.
/// - `work`: how many diagonals the searches may extend in all. If the first
///   search runs out it gives up in the same way. If a later one does, the
///   part of the inputs it was looking at is emitted as a deletion and an
///   insertion, and so is every part searched after it.
///
/// With both limits at `usize::MAX` the script is always a shortest one.
pub(crate) fn diff_within<T: Eq>(
    old: &[T],
    new: &[T],
    max_d: usize,
    mut work: usize,
    emit: &mut impl FnMut(Op, usize),
) -> Result<(), TooFar> {
    let mut frontiers = Frontiers::new();
    recurse(old, new, &mut frontiers, Some(max_d), &mut work, emit)
}

/// The work a search of inputs with `symbols` symbols in total is worth when
/// a shortest script is not required.
///
/// It is in proportion to the inputs, up to a ceiling, which keeps the time
/// spent on them in proportion to their size however different they are.
/// Inputs that need more have so little in common that most of what a full
/// search would keep is chance. The floor lets any two inputs of a few
/// hundred symbols be compared in full, which takes no time worth saving.
pub(crate) fn work_for(symbols: usize) -> usize {
    const PER_SYMBOL: usize = 1024;
    const FLOOR: usize = 1 << 16;
    const CEILING: usize = 1 << 26;
    symbols.saturating_mul(PER_SYMBOL).clamp(FLOOR, CEILING)
}

/// The furthest point reached on each diagonal by the forward and the reverse
/// search. Shared by every sub-problem, and grown as a search widens: a
/// search that ends after few edits needs little room however long the
/// inputs are.
struct Frontiers {
    /// Each holds diagonals `-radius..=radius`, diagonal 0 at index `radius`.
    forward: Vec<isize>,
    reverse: Vec<isize>,
    radius: usize,
}

impl Frontiers {
    /// Frontiers that take no memory until a search needs them: many inputs
    /// are settled by their common ends alone.
    fn new() -> Self {
        Frontiers {
            forward: Vec::new(),
            reverse: Vec::new(),
            radius: 0,
        }
    }

    /// Makes room for diagonals `-radius..=radius`, keeping what is there.
    fn widen(&mut self, radius: usize) {
        if radius <= self.radius {
            return;
        }
        // Start with some room, then at least double, so that widening one
        // diagonal at a time is cheap.
        let radius = radius.max(2 * self.radius).max(16);
        let shift = radius - self.radius;
        for frontier in [&mut self.forward, &mut self.reverse] {
            let mut wider = vec![0; 2 * radius + 1];
            wider[shift..shift + frontier.len()].copy_from_slice(frontier);
            *frontier = wider;
        }
        self.radius = radius;
    }
}

fn recurse<T: Eq>(
    old: &[T],
    new: &[T],
    frontiers: &mut Frontiers,
    // The edit limit, for the first search only.
    first: Option<usize>,
    work: &mut usize,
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
        match bisect(old, new, frontiers, first.unwrap_or(usize::MAX), work) {
            Ok(split) => split,
            Err(TooFar) if first.is_some() => return Err(TooFar),
            // Out of work part of the way through: settle for a replacement.
            Err(TooFar) => None,
        }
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
        recurse(&old[..x], &new[..y], frontiers, None, work, emit)?;
        recurse(&old[x..], &new[y..], frontiers, None, work, emit)?;
    } else {
        // An empty input, a single symbol that is not in the other input,
        // nothing in common, or no work left to find out.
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
/// searches have not met after `limit` edits each or `work` runs out.
///
/// Both inputs must be non-empty and share no prefix or suffix.
fn bisect<T: Eq>(
    old: &[T],
    new: &[T],
    frontiers: &mut Frontiers,
    limit: usize,
    work: &mut usize,
) -> Result<Option<(usize, usize)>, TooFar> {
    let n = old.len() as isize;
    let m = new.len() as isize;
    let max_d = (n + m + 1) / 2;

    // A frontier holds -1 on diagonals the search has not reached. Earlier
    // sub-problems leave stale values behind, so the diagonals are reset as
    // the search widens instead of all at once: that keeps a search that
    // ends after few edits cheap however long the inputs are.
    frontiers.widen(1);
    for frontier in [&mut frontiers.forward, &mut frontiers.reverse] {
        frontier[frontiers.radius - 1] = -1;
        frontier[frontiers.radius] = -1;
        frontier[frontiers.radius + 1] = 0;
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
        // This round extends up to d + 1 diagonals in each direction.
        let cost = 2 * (d as usize + 1);
        if d as usize > limit {
            return Err(TooFar);
        }
        let Some(left) = work.checked_sub(cost) else {
            // Leave nothing for later searches either: they would only find
            // the odd small match in a text that is otherwise given up on.
            *work = 0;
            return Err(TooFar);
        };
        *work = left;
        // This round reads diagonals -d - 1 to d + 1.
        frontiers.widen(d as usize + 1);
        let center = frontiers.radius as isize;
        // Index of diagonal `k` (x - y for the forward search) in a frontier.
        let at = |k: isize| (center + k) as usize;
        let (forward, reverse) = (&mut frontiers.forward, &mut frontiers.reverse);
        if d > 0 {
            for frontier in [&mut *forward, &mut *reverse] {
                frontier[at(-d - 1)] = -1;
                frontier[at(d + 1)] = -1;
            }
        }

        // Extend the forward path by one edit.
        let mut k1 = -d + k1_start;
        // The frontier on the diagonal below the current one.
        let mut below = forward[at(k1 - 1)];
        while k1 <= d - k1_end {
            // Step right from the diagonal below or down from the one above,
            // whichever gets further. The unreached diagonals around the
            // range hold -1, so the ends of the range need no special case.
            let above = forward[at(k1 + 1)];
            let mut x1 = above.max(below + 1);
            below = above;
            let mut y1 = x1 - k1;
            // A negative coordinate wraps to a huge one and fails the test.
            if (x1 as usize) < old.len()
                && (y1 as usize) < new.len()
                && old[x1 as usize] == new[y1 as usize]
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
        let mut below = reverse[at(k2 - 1)];
        while k2 <= d - k2_end {
            let above = reverse[at(k2 + 1)];
            let mut x2 = above.max(below + 1);
            below = above;
            let mut y2 = x2 - k2;
            if (x2 as usize) < old.len()
                && (y2 as usize) < new.len()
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

    /// The runs of a shortest script, with no limit on the search.
    fn script(old: &str, new: &str) -> Vec<(Op, usize)> {
        let mut runs = Vec::new();
        let unlimited = diff_within(
            old.as_bytes(),
            new.as_bytes(),
            usize::MAX,
            usize::MAX,
            &mut |op, len| runs.push((op, len)),
        );
        assert_eq!(unlimited, Ok(()));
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
            let result = diff_within(old, new, max_d, usize::MAX, &mut |op, len| {
                runs.push((op, len))
            });
            (result, runs.len())
        };
        // Twelve edits: the two paths meet after six each.
        assert_eq!(attempt(5), (Err(TooFar), 0));
        assert_eq!(attempt(6).0, Ok(()));
        assert_eq!(attempt(usize::MAX).1, attempt(6).1);
    }

    #[test]
    fn a_search_out_of_work_settles_for_replacements() {
        // Edits spread over a long text: the first search splits it, and the
        // searches of the halves need work of their own.
        let old: Vec<u8> = (0..2_000).map(|i| b'a' + (i % 7) as u8).collect();
        let mut new = old.clone();
        for at in (0..new.len()).step_by(40) {
            new[at] = b'X';
        }
        let attempt = |work: usize| {
            let mut runs = Vec::new();
            let result = diff_within(&old, &new, usize::MAX, work, &mut |op, len| {
                runs.push((op, len))
            });
            let rebuilt_old: usize = runs
                .iter()
                .filter(|run| run.0 != Op::Insert)
                .map(|run| run.1)
                .sum();
            let rebuilt_new: usize = runs
                .iter()
                .filter(|run| run.0 != Op::Delete)
                .map(|run| run.1)
                .sum();
            let edits: usize = runs
                .iter()
                .filter(|run| run.0 != Op::Equal)
                .map(|run| run.1)
                .sum();
            (result, rebuilt_old, rebuilt_new, edits)
        };

        // With enough work the script is the shortest: 50 chars replaced.
        assert_eq!(attempt(usize::MAX), (Ok(()), 2_000, 2_000, 100));
        // With none at all, the first search gives up.
        assert_eq!(attempt(0).0, Err(TooFar));
        // In between, it is longer but still covers both texts.
        let (result, rebuilt_old, rebuilt_new, edits) = attempt(3_500);
        assert_eq!((result, rebuilt_old, rebuilt_new), (Ok(()), 2_000, 2_000));
        assert!(edits > 100, "{edits} edit symbols");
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

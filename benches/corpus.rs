//! Compares inkdiff with other Rust diff crates on a corpus of real revisions.
//!
//! Fetch the corpus once with `benches/corpus/fetch.sh`, then run
//! `cargo bench --bench corpus`. For the second corpus, which nothing was
//! tuned on, pass its name to both: `fetch.sh holdout` and
//! `cargo bench --bench corpus -- holdout`. For every engine this reports:
//!
//! - median throughput: the median, over all old -> new pairs, of the bytes of
//!   input (old plus new) processed per second;
//! - total time to diff the whole corpus;
//! - edit bytes: the bytes of text reported as deleted or inserted, summed
//!   over the corpus. Smaller means a tighter diff;
//! - edits: the number of deletions and insertions, summed over the corpus.
//!   Smaller means a less fragmented diff.
//!
//! The engines fall in two groups. Some return a shortest diff, or close to
//! one. The others then tidy it for reading, which trades more edit bytes for
//! fewer edits, so the two groups should be compared separately.

use std::fs;
use std::hint::black_box;
use std::path::Path;
use std::time::{Duration, Instant};

/// The size of a diff.
#[derive(Clone, Copy, Default)]
struct Size {
    /// Bytes of text deleted or inserted.
    bytes: usize,
    /// Number of deletions and insertions.
    edits: usize,
}

impl Size {
    /// Adds up the lengths of the deletions and insertions of a diff.
    fn of(changes: impl Iterator<Item = usize>) -> Size {
        changes.fold(Size::default(), |size, len| Size {
            bytes: size.bytes + len,
            edits: size.edits + 1,
        })
    }
}

/// A diff engine under test.
type Engine = fn(&str, &str) -> Size;

/// The engines that tidy their diff for reading, then those that do not.
const ENGINES: [(&str, Engine); 7] = [
    ("inkdiff", |old, new| inkdiff_size(&inkdiff::diff(old, new))),
    ("dissimilar", dissimilar_size),
    ("dmp-rs + semantic cleanup", |old, new| {
        dmp_size(old, new, true)
    }),
    ("inkdiff (minimal)", |old, new| {
        inkdiff_size(&inkdiff::diff_minimal(old, new))
    }),
    ("similar (Myers, chars)", similar_size),
    ("dmp-rs", |old, new| dmp_size(old, new, false)),
    ("dmp-rs (no line mode)", dmp_exact_size),
];

/// Panics unless `edits` turn `old` into `new`: a diff that does not is not
/// worth timing.
fn assert_rebuilds(edits: &[inkdiff::Diff], old: &str, new: &str) {
    let (mut rebuilt_old, mut rebuilt_new) = (String::new(), String::new());
    for edit in edits {
        match edit {
            inkdiff::Diff::Equal(text) => {
                rebuilt_old += text;
                rebuilt_new += text;
            }
            inkdiff::Diff::Delete(text) => rebuilt_old += text,
            inkdiff::Diff::Insert(text) => rebuilt_new += text,
        }
    }
    assert!(
        rebuilt_old == old && rebuilt_new == new,
        "inkdiff returned a wrong diff"
    );
}

fn inkdiff_size(edits: &[inkdiff::Diff]) -> Size {
    Size::of(edits.iter().filter_map(|edit| match edit {
        inkdiff::Diff::Equal(_) => None,
        inkdiff::Diff::Delete(text) | inkdiff::Diff::Insert(text) => Some(text.len()),
    }))
}

fn dissimilar_size(old: &str, new: &str) -> Size {
    Size::of(
        dissimilar::diff(old, new)
            .iter()
            .filter_map(|chunk| match chunk {
                dissimilar::Chunk::Equal(_) => None,
                dissimilar::Chunk::Delete(text) | dissimilar::Chunk::Insert(text) => {
                    Some(text.len())
                }
            }),
    )
}

fn similar_size(old: &str, new: &str) -> Size {
    let old: Vec<char> = old.chars().collect();
    let new: Vec<char> = new.chars().collect();
    let bytes = |chars: &[char]| chars.iter().map(|c| c.len_utf8()).sum::<usize>();
    let ops = similar::capture_diff_slices(similar::Algorithm::Myers, &old, &new);
    // A replacement counts as a deletion and an insertion, as for the others.
    Size::of(ops.iter().flat_map(|op| {
        let (tag, old_range, new_range) = op.as_tag_tuple();
        let deleted = (tag != similar::DiffTag::Equal && !old_range.is_empty())
            .then(|| bytes(&old[old_range]));
        let inserted = (tag != similar::DiffTag::Equal && !new_range.is_empty())
            .then(|| bytes(&new[new_range]));
        deleted.into_iter().chain(inserted)
    }))
}

/// diff-match-patch-rs on bytes, with its defaults but for the timeout.
fn dmp_size(old: &str, new: &str, semantic_cleanup: bool) -> Size {
    use diff_match_patch_rs::{DiffMatchPatch, Efficient, Ops};
    let mut dmp = DiffMatchPatch::new();
    dmp.set_timeout(None);
    let mut diffs = dmp
        .diff_main::<Efficient>(old, new)
        .expect("diff-match-patch-rs failed");
    if semantic_cleanup {
        DiffMatchPatch::diff_cleanup_semantic(&mut diffs);
    }
    Size::of(
        diffs
            .iter()
            .filter(|diff| diff.op() != Ops::Equal)
            .map(|diff| diff.size()),
    )
}

fn dmp_exact_size(old: &str, new: &str) -> Size {
    use diff_match_patch_rs::{DiffMatchPatch, Efficient, Ops};
    let mut dmp = DiffMatchPatch::new();
    dmp.set_timeout(None);
    dmp.set_checklines(false);
    let diffs = dmp
        .diff_main::<Efficient>(old, new)
        .expect("diff-match-patch-rs failed");
    Size::of(
        diffs
            .iter()
            .filter(|diff| diff.op() != Ops::Equal)
            .map(|diff| diff.size()),
    )
}

/// Loads every directory of the corpus as consecutive (old, new) pairs.
fn load_pairs(corpus: &Path) -> Vec<(String, String)> {
    let mut dirs: Vec<_> = fs::read_dir(corpus)
        .unwrap_or_else(|_| {
            panic!(
                "no corpus at {}: run benches/corpus/fetch.sh",
                corpus.display()
            )
        })
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();

    let mut pairs = Vec::new();
    for dir in dirs {
        let mut files: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        files.sort();
        let revisions: Vec<String> = files
            .iter()
            .map(|file| fs::read_to_string(file).unwrap())
            .collect();
        for pair in revisions.windows(2) {
            pairs.push((pair[0].clone(), pair[1].clone()));
        }
    }
    pairs
}

/// Times one diff: the fastest of up to five runs, stopping early once the
/// runs have taken 100 ms in total so slow diffs do not dominate the wait.
fn time(engine: Engine, old: &str, new: &str) -> (Duration, Size) {
    let mut best = Duration::MAX;
    let mut spent = Duration::ZERO;
    let mut size = Size::default();
    for _ in 0..5 {
        let start = Instant::now();
        size = black_box(engine(black_box(old), black_box(new)));
        let elapsed = start.elapsed();
        best = best.min(elapsed);
        spent += elapsed;
        if spent > Duration::from_millis(100) {
            break;
        }
    }
    (best, size)
}

fn main() {
    // The corpus is named by the first argument that is not a flag of cargo's.
    let directory = match std::env::args().skip(1).find(|arg| !arg.starts_with('-')) {
        Some(name) => format!("target/corpus-{name}"),
        None => "target/corpus".to_string(),
    };
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join(directory);
    let pairs = load_pairs(&corpus);
    let bytes: usize = pairs.iter().map(|(old, new)| old.len() + new.len()).sum();
    println!(
        "corpus: {} pairs, {:.1} MB of input\n",
        pairs.len(),
        bytes as f64 / 1e6
    );
    for (old, new) in &pairs {
        assert_rebuilds(&inkdiff::diff(old, new), old, new);
        assert_rebuilds(&inkdiff::diff_minimal(old, new), old, new);
    }
    println!(
        "{:<26} {:>12} {:>9} {:>11} {:>7}",
        "engine", "median MB/s", "total s", "edit bytes", "edits"
    );

    let mut medians = Vec::new();
    for (name, engine) in ENGINES {
        let mut throughputs = Vec::new();
        let mut total = Duration::ZERO;
        let mut size = Size::default();
        for (old, new) in &pairs {
            let (elapsed, pair_size) = time(engine, old, new);
            throughputs.push((old.len() + new.len()) as f64 / 1e6 / elapsed.as_secs_f64());
            total += elapsed;
            size.bytes += pair_size.bytes;
            size.edits += pair_size.edits;
        }
        throughputs.sort_by(f64::total_cmp);
        let median = throughputs[throughputs.len() / 2];
        medians.push(median);
        println!(
            "{name:<26} {median:>12.1} {:>9.3} {:>11} {:>7}",
            total.as_secs_f64(),
            size.bytes,
            size.edits
        );
    }

    println!(
        "\nheadline: inkdiff median throughput is {:.2}x the faster of dissimilar and similar, \
         and {:.2}x diff-match-patch-rs",
        medians[0] / medians[1].max(medians[4]),
        medians[0] / medians[5]
    );
}

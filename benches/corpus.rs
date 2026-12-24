//! Compares inkdiff with other Rust diff crates on a corpus of real revisions.
//!
//! Fetch the corpus once with `benches/corpus/fetch.sh`, then run
//! `cargo bench --bench corpus`. For every engine this reports:
//!
//! - median throughput: the median, over all old -> new pairs, of the bytes of
//!   input (old plus new) processed per second;
//! - total time to diff the whole corpus;
//! - edit size: the bytes of text reported as deleted or inserted, summed
//!   over the corpus. Smaller means a tighter diff.

use std::fs;
use std::hint::black_box;
use std::path::Path;
use std::time::{Duration, Instant};

/// A diff engine under test: returns the edit size in bytes.
type Engine = fn(&str, &str) -> usize;

const ENGINES: [(&str, Engine); 5] = [
    ("inkdiff", |old, new| {
        inkdiff_edit_size(&inkdiff::diff(old, new))
    }),
    ("dissimilar", dissimilar_edit_size),
    ("similar (Myers, chars)", similar_edit_size),
    ("diff-match-patch-rs", dmp_edit_size),
    ("inkdiff (minimal)", |old, new| {
        inkdiff_edit_size(&inkdiff::diff_minimal(old, new))
    }),
];

fn inkdiff_edit_size(edits: &[inkdiff::Diff]) -> usize {
    edits
        .iter()
        .map(|edit| match edit {
            inkdiff::Diff::Equal(_) => 0,
            inkdiff::Diff::Delete(text) | inkdiff::Diff::Insert(text) => text.len(),
        })
        .sum()
}

fn dissimilar_edit_size(old: &str, new: &str) -> usize {
    dissimilar::diff(old, new)
        .iter()
        .map(|chunk| match chunk {
            dissimilar::Chunk::Equal(_) => 0,
            dissimilar::Chunk::Delete(text) | dissimilar::Chunk::Insert(text) => text.len(),
        })
        .sum()
}

fn similar_edit_size(old: &str, new: &str) -> usize {
    let old: Vec<char> = old.chars().collect();
    let new: Vec<char> = new.chars().collect();
    let bytes = |chars: &[char]| chars.iter().map(|c| c.len_utf8()).sum::<usize>();
    similar::capture_diff_slices(similar::Algorithm::Myers, &old, &new)
        .iter()
        .map(|op| {
            let (_, old_range, new_range) = op.as_tag_tuple();
            match op.tag() {
                similar::DiffTag::Equal => 0,
                _ => bytes(&old[old_range]) + bytes(&new[new_range]),
            }
        })
        .sum()
}

fn dmp_edit_size(old: &str, new: &str) -> usize {
    use diff_match_patch_rs::{DiffMatchPatch, Efficient, Ops};
    let mut dmp = DiffMatchPatch::new();
    dmp.set_timeout(None);
    dmp.diff_main::<Efficient>(old, new)
        .expect("diff-match-patch-rs failed")
        .iter()
        .map(|diff| match diff.op() {
            Ops::Equal => 0,
            Ops::Delete | Ops::Insert => diff.size(),
        })
        .sum()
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
fn time(engine: Engine, old: &str, new: &str) -> (Duration, usize) {
    let mut best = Duration::MAX;
    let mut spent = Duration::ZERO;
    let mut edit_size = 0;
    for _ in 0..5 {
        let start = Instant::now();
        edit_size = black_box(engine(black_box(old), black_box(new)));
        let elapsed = start.elapsed();
        best = best.min(elapsed);
        spent += elapsed;
        if spent > Duration::from_millis(100) {
            break;
        }
    }
    (best, edit_size)
}

fn main() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/corpus");
    let pairs = load_pairs(&corpus);
    let bytes: usize = pairs.iter().map(|(old, new)| old.len() + new.len()).sum();
    println!(
        "corpus: {} pairs, {:.1} MB of input\n",
        pairs.len(),
        bytes as f64 / 1e6
    );
    println!(
        "{:<24} {:>16} {:>12} {:>14}",
        "engine", "median MB/s", "total s", "edit bytes"
    );

    let mut medians = Vec::new();
    for (name, engine) in ENGINES {
        let mut throughputs = Vec::new();
        let mut total = Duration::ZERO;
        let mut edit_size = 0;
        for (old, new) in &pairs {
            let (elapsed, size) = time(engine, old, new);
            throughputs.push((old.len() + new.len()) as f64 / 1e6 / elapsed.as_secs_f64());
            total += elapsed;
            edit_size += size;
        }
        throughputs.sort_by(f64::total_cmp);
        let median = throughputs[throughputs.len() / 2];
        medians.push(median);
        println!(
            "{name:<24} {median:>16.1} {:>12.3} {edit_size:>14}",
            total.as_secs_f64()
        );
    }

    println!(
        "\nheadline: inkdiff median throughput is {:.2}x the faster of dissimilar and similar, \
         and {:.2}x diff-match-patch-rs",
        medians[0] / medians[1].max(medians[2]),
        medians[0] / medians[3]
    );
}

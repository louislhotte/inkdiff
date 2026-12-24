//! Compares inkdiff with other Rust diff crates on short texts.
//!
//! The corpus benchmark measures whole files. Diffing one line or one field
//! at a time is as common, and there the fixed cost of a call matters more
//! than the speed of the search. Run with `cargo bench --bench short`.
//!
//! The texts are made of a few common words, so that the result does not
//! depend on anything outside this file.

use std::hint::black_box;
use std::time::Instant;

/// A diff engine under test: returns the number of edits, so that the diff
/// is used.
type Engine = fn(&str, &str) -> usize;

const ENGINES: [(&str, Engine); 4] = [
    ("inkdiff", |old, new| inkdiff::diff(old, new).len()),
    ("inkdiff (minimal)", |old, new| {
        inkdiff::diff_minimal(old, new).len()
    }),
    ("dissimilar", |old, new| dissimilar::diff(old, new).len()),
    ("dmp-rs + semantic cleanup", dmp),
];

fn dmp(old: &str, new: &str) -> usize {
    use diff_match_patch_rs::{DiffMatchPatch, Efficient};
    let mut dmp = DiffMatchPatch::new();
    dmp.set_timeout(None);
    let mut diffs = dmp
        .diff_main::<Efficient>(old, new)
        .expect("diff-match-patch-rs failed");
    DiffMatchPatch::diff_cleanup_semantic(&mut diffs);
    diffs.len()
}

const WORDS: [&str; 20] = [
    "the", "quick", "brown", "fox", "jumps", "over", "lazy", "dog", "value", "result", "let",
    "return", "config", "error", "handle", "user", "name", "count", "index", "buffer",
];

/// A small deterministic pseudo-random generator (xorshift64).
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

/// 2,000 pairs of texts of `words` words, the second with `changed` of them
/// replaced by another word.
fn pairs(rng: &mut Rng, words: usize, changed: usize) -> Vec<(String, String)> {
    (0..2_000)
        .map(|_| {
            let old: Vec<&str> = (0..words).map(|_| WORDS[rng.below(WORDS.len())]).collect();
            let mut new = old.clone();
            for _ in 0..changed {
                new[rng.below(words)] = WORDS[rng.below(WORDS.len())];
            }
            (old.join(" "), new.join(" "))
        })
        .collect()
}

/// The time of one call in nanoseconds: the fastest of seven passes over
/// `pairs`, divided by their number.
fn time(engine: Engine, pairs: &[(String, String)]) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..7 {
        let start = Instant::now();
        for (old, new) in pairs {
            black_box(engine(black_box(old), black_box(new)));
        }
        best = best.min(start.elapsed().as_secs_f64());
    }
    best * 1e9 / pairs.len() as f64
}

fn main() {
    let mut rng = Rng(0x1234_5678_9ABC_DEF0);
    let cases = [
        ("identical lines of 8 words", pairs(&mut rng, 8, 0)),
        ("lines of 8 words, 1 changed", pairs(&mut rng, 8, 1)),
        ("sentences of 24 words, 3 changed", pairs(&mut rng, 24, 3)),
        (
            "paragraphs of 120 words, 6 changed",
            pairs(&mut rng, 120, 6),
        ),
    ];

    print!("{:<36}", "ns per diff");
    for (name, _) in ENGINES {
        print!(" {name:>26}");
    }
    println!();
    for (case, pairs) in &cases {
        print!("{case:<36}");
        for (_, engine) in ENGINES {
            print!(" {:>26.0}", time(engine, pairs));
        }
        println!();
    }
}

# inkdiff

A fast text diffing engine in Rust, with the output quality of
[diff-match-patch](https://github.com/google/diff-match-patch).

```rust
use inkdiff::{Diff, diff};

assert_eq!(
    diff("The quick brown fox.", "The quick red fox."),
    [
        Diff::Equal("The quick "),
        Diff::Delete("brown"),
        Diff::Insert("red"),
        Diff::Equal(" fox."),
    ],
);
```

## What it does

Two functions, both returning a list of `Equal`, `Delete` and `Insert` edits
that borrow their text from the inputs:

- **`diff(old, new)`** is the one to show to people. It finds a short diff,
  the shortest one when the texts are close, and tidies it as
  diff-match-patch's semantic cleanup does: letters that two different words
  happen to share are not reported as unchanged, and edits sit on word and
  line boundaries where they can. The time it takes is at most in proportion
  to the size of the texts.
- **`diff_minimal(old, new)`** returns a shortest diff as it is: no other diff
  deletes and inserts fewer chars. It is slow on large texts with little in
  common.

Both guarantee that the edits rebuild `old` and `new` exactly, that no edit is
empty, that no two consecutive edits are of the same kind, and that no edit
starts or ends inside a `char`.

The library has no dependencies and no `unsafe` code. It needs Rust 1.88 or
later.

## How it works

1. **Common prefix and suffix** are set aside, comparing bytes in chunks.
2. **Myers' O(ND) algorithm**, in the middle-snake form of diff-match-patch's
   `diff_bisect`, finds a shortest diff of what is left.
3. In `diff`, that search is given a limit. **When the texts differ too much
   for it, whole lines are compared first**, then the words of the lines that
   changed, and only the words that changed are compared byte by byte.
   - Lines are matched regardless of the whitespace around them, so text that
     was re-indented, or had its line endings changed, still lines up.
   - A line or word found in one text only is left out of the comparison.
   - When there is still too much to compare at once, the lines or words that
     occur exactly once in each text serve as anchors, as in a patience diff.
4. **Cleanup** passes merge and reorder edits, drop matches that are shorter
   than the changes around them, and slide edits onto word, sentence and line
   boundaries.

Every search in `diff` has work in proportion to the size of what it compares.
One that runs out keeps going only if the texts have turned out to be alike.
Otherwise what it has not compared is reported as replaced: two unrelated
texts come out as one replacement in a fraction of a second, where a full
search would take time that grows with the square of their length.

## Benchmarks

All on an Apple M4 Max with rustc 1.93, one run each. Throughput moves by
about 10% between runs; edit sizes do not.

### Whole files

`benches/corpus.rs` diffs 300 pairs of consecutive revisions of real files
with each engine. There are two corpora:

- the **first** (36 MB: prose, Rust, Python, JavaScript and changelogs from
  four repositories) is the one the limits in inkdiff were chosen on;
- the **held-out** one (27 MB: TypeScript, Rust, changelogs, and French and
  Chinese prose from five other repositories) was never used to choose
  anything.

First corpus:

| engine | median MB/s | total s | edit bytes | edits |
|---|---:|---:|---:|---:|
| **inkdiff `diff`** | 12,008 | 0.047 | 233,148 | 6,739 |
| [dissimilar](https://crates.io/crates/dissimilar) | 757 | 1.304 | 233,302 | 6,834 |
| [diff-match-patch-rs](https://crates.io/crates/diff-match-patch-rs) + semantic cleanup | 3,343 | 0.126 | 233,756 | 7,066 |
| | | | | |
| **inkdiff `diff_minimal`** | 9,372 | 0.535 | 199,974 | 17,045 |
| [similar](https://crates.io/crates/similar) (Myers, chars) | 891 | 0.949 | 492,868 | 94,750 |
| diff-match-patch-rs | 4,290 | 0.116 | 199,984 | 16,964 |
| diff-match-patch-rs, no line mode | 3,707 | 0.639 | 199,958 | 17,041 |

Held-out corpus:

| engine | median MB/s | total s | edit bytes | edits |
|---|---:|---:|---:|---:|
| **inkdiff `diff`** | 21,278 | 0.621 | 877,133 | 6,687 |
| dissimilar | 913 | 9.620 | 875,515 | 6,758 |
| diff-match-patch-rs + semantic cleanup | 4,457 | 5.297 | 904,999 | 5,951 |
| | | | | |
| **inkdiff `diff_minimal`** | 15,801 | 4.415 | 754,483 | 34,467 |
| similar (Myers, chars) | 1,132 | 0.829 | 996,181 | 87,003 |
| diff-match-patch-rs | 5,846 | 5.126 | 754,171 | 34,680 |
| diff-match-patch-rs, no line mode | 7,212 | 9.058 | 754,115 | 34,639 |

- *Median MB/s* is the median over the pairs of input bytes per second; most
  pairs are small edits to a large file. *Total s* is the time for the whole
  corpus, which a few heavily rewritten pairs dominate.
- *Edit bytes* is the text reported as deleted or inserted, and *edits* the
  number of deletions and insertions. The first three engines tidy their diff
  for reading, which trades more bytes for fewer edits; compare them with each
  other, and the last four with each other.
- `diff` gives byte-for-byte the same output as dissimilar on 252 pairs of the
  first corpus and 246 of the held-out one. In total it reports 0.07% fewer
  edit bytes than dissimilar on the first and 0.18% more on the held-out one,
  with fewer edits on both.
- diff-match-patch-rs diffs bytes and can split a multi-byte char, which is
  how it gets below the minimal edit size.

To reproduce:

```sh
benches/corpus/fetch.sh            # the first corpus, into target/corpus
cargo bench --bench corpus
benches/corpus/fetch.sh holdout    # the held-out one, into target/corpus-holdout
cargo bench --bench corpus -- holdout
```

### Short texts

`cargo bench --bench short` times one call on generated texts, in nanoseconds:

| | inkdiff `diff` | inkdiff `diff_minimal` | dissimilar | dmp-rs + cleanup |
|---|---:|---:|---:|---:|
| identical lines of 8 words | 154 | 123 | 429 | 171 |
| lines of 8 words, 1 changed | 690 | 375 | 955 | 1,143 |
| sentences of 24 words, 3 changed | 2,180 | 1,566 | 4,790 | 5,471 |
| paragraphs of 120 words, 6 changed | 6,574 | 5,097 | 20,867 | 18,033 |

### Texts that are hard to compare

Generated inputs where a shortest diff takes a search close to the square of
the size. These are not among the repository's benchmarks, and each figure
is a single measurement.

| input | size | inkdiff `diff` | dissimilar | dmp-rs + cleanup |
|---|---:|---:|---:|---:|
| unrelated prose, 500 lines each | 31 KB + 31 KB | 0.04 s | 3.4 s | 2.1 s |
| unrelated prose, 16,000 lines each | 1 MB + 1 MB | 0.26 s | | |
| table of 3,000 rows, one value flipped on each | 68 KB + 66 KB | 0.03 s | 0.89 s | 0.64 s |
| table of 30,000 rows, one value flipped on each | 713 KB + 693 KB | 0.06 s | 87 s | |
| 8,000 lines, every 20th char changed | 500 KB + 500 KB | 0.12 s | | |

Unrelated texts are reported as one replacement. The tables and the text with
scattered changes are diffed in full: one change per flipped value and per
changed char.

## Differences from diff-match-patch

- Only diffing is implemented, not matching or patching.
- There is no timeout. `diff` bounds its work by counting steps, so its output
  does not depend on how fast or busy the machine is.
- Line mode matches lines regardless of surrounding whitespace, and is followed
  by a word mode. Both skip what is in one text only and can anchor on what
  occurs once in each.
- Letters and digits of any script count as part of a word when edits are
  moved onto boundaries. diff-match-patch treats every non-ASCII letter as
  punctuation.
- Lengths are compared in chars, not UTF-16 units, when deciding whether a
  match is short. This only differs for chars outside the Basic Multilingual
  Plane, such as emoji, which count once and not twice.

## Limits

- Edits fall between `char`s, not between what a reader sees as characters.
  An edit can separate a letter from a combining accent that follows it, or
  fall inside an emoji made of several `char`s.
- `diff` gives up on a passage when a search runs out of work and less than
  one symbol in eight has matched so far. Unrelated texts are meant to end
  that way; a large text of which a fifth has changed, spread evenly and with
  no line or word left whole to hold on to, ends that way too and is reported
  as replaced.
- Large texts that are alike but differ in tens of thousands of places are
  where `diff` is slowest: about 0.7 MB/s in the worst case measured (650 KB
  of two-byte words with a space doubled after every tenth, 0.9 s).
- The library builds for `wasm32-unknown-unknown`, but there are no
  JavaScript bindings.

## Development

```sh
git config core.hooksPath .githooks   # once per clone
cargo test
```

The hooks check formatting, clippy and the tests before each commit, and that
commit subjects follow Conventional Commits.

## License

Apache-2.0

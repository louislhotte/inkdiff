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

- **`diff(old, new)`** is the one to show to people. It finds a shortest diff
  and tidies it as diff-match-patch's semantic cleanup does: letters that two
  different words happen to share are not reported as unchanged, and edits sit
  on word and line boundaries where they can.
- **`diff_minimal(old, new)`** returns a shortest diff as it is: no other diff
  deletes and inserts fewer chars.

Both guarantee that the edits rebuild `old` and `new` exactly, that no edit is
empty, that no two consecutive edits are of the same kind, and that no edit
starts or ends inside a `char`.

The library has no dependencies and no `unsafe` code.

## How it works

1. **Common prefix and suffix** are set aside, comparing bytes in chunks.
2. **Myers' O(ND) algorithm**, in the middle-snake form of diff-match-patch's
   `diff_bisect`, finds a shortest diff of what is left. It runs on bytes when
   the text is ASCII and on chars otherwise.
3. For `diff`, that search is given a limit. **When the texts differ too much
   for it, whole lines are compared first**, then the words of the lines that
   changed, and only the words that changed are compared char by char. Lines
   are matched regardless of the whitespace around them, so re-indented code
   still lines up.
4. **Cleanup** passes merge and reorder edits, drop matches that are shorter
   than the changes around them, and slide edits onto word, sentence and line
   boundaries.

`diff` also bounds its work in proportion to the size of the inputs. Two texts
with nothing in common are reported as one replacement in a fraction of a
second, instead of after a search that grows with the square of their length.

## Benchmark

`benches/corpus.rs` diffs 300 pairs of consecutive revisions of real files
(prose, Rust, Python, JavaScript and changelogs from four public repositories,
36 MB of input) with each engine.

| engine | median MB/s | total s | edit bytes | edits |
|---|---:|---:|---:|---:|
| **inkdiff `diff`** | 7066 | 0.072 | 233,298 | 6,735 |
| [dissimilar](https://crates.io/crates/dissimilar) | 675 | 1.444 | 233,302 | 6,834 |
| [diff-match-patch-rs](https://crates.io/crates/diff-match-patch-rs) + semantic cleanup | 2850 | 0.137 | 233,756 | 7,066 |
| | | | | |
| **inkdiff `diff_minimal`** | 7284 | 0.962 | 199,974 | 17,045 |
| [similar](https://crates.io/crates/similar) (Myers, chars) | 808 | 1.001 | 492,868 | 94,750 |
| diff-match-patch-rs | 3649 | 0.120 | 199,984 | 16,964 |
| diff-match-patch-rs, no line mode | 3428 | 0.653 | 199,958 | 17,041 |

- *Median MB/s* is the median over the pairs of input bytes per second; most
  pairs are small edits to a large file. *Total s* is the time for the whole
  corpus, which a few heavily rewritten pairs dominate.
- *Edit bytes* is the text reported as deleted or inserted, and *edits* the
  number of deletions and insertions. The first three engines tidy their diff
  for reading, which trades more bytes for fewer edits; compare them with each
  other, and the last four with each other.
- diff-match-patch-rs without line mode is below the minimal edit size because
  it diffs bytes and can split a multi-byte char.

One run on an Apple M4 Max with rustc 1.93; throughput moves by about 10%
between runs, edit sizes do not. On this corpus `diff` gives byte-for-byte the
same output as dissimilar on 252 of the 300 pairs.

To reproduce:

```sh
benches/corpus/fetch.sh        # downloads the pinned corpus into target/corpus
cargo bench --bench corpus
```

## Differences from diff-match-patch

- Only diffing is implemented, not matching or patching.
- There is no timeout. `diff` bounds its work by counting steps, so its output
  does not depend on how fast or busy the machine is.
- Line mode matches lines regardless of surrounding whitespace, and is followed
  by a word mode.
- Letters and digits of any script count as part of a word when edits are
  moved onto boundaries. diff-match-patch treats every non-ASCII letter as
  punctuation.
- Lengths are compared in chars, not UTF-16 units, when deciding whether a
  match is short. This only differs for chars outside the Basic Multilingual
  Plane, such as emoji, which count once and not twice.

## Development

```sh
git config core.hooksPath .githooks   # once per clone
cargo test
```

The hooks check formatting, clippy and the tests before each commit, and that
commit subjects follow Conventional Commits.

## License

Apache-2.0

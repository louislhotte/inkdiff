# review

Writes a page to review what a branch changes, from any git repository: every
file, old lines against new ones, with the part of each line that changed
marked by `inkdiff::diff`.

![A pull request of inkdiff itself](screenshots/overview.png)

```sh
cd demos/review
cargo run --release -- --repo ../..       # the last branch merged into this one
open review.html
```

To review something else, name the two commits as you would to open a pull
request, the branch it goes into first:

```sh
cargo run --release -- --repo ~/src/project main my-branch
cargo run --release -- --repo ../.. 75527c7^1 75527c7^2 --title "Bounded work"
```

The second command gives the page in the screenshots: a pull request of this
repository, 4 files and 98 KB of text, compared in about a millisecond.

## What the page does

| | |
|---|---|
| ![Lines that only moved in are shown once](screenshots/unified.png) | ![Old lines beside new ones](screenshots/split-dark.png) |

- Each file is compared as a whole, by chars, and the result is laid out by
  lines. A line that was edited sits against the line it replaces, with only
  what changed marked; a line diff would show the two lines whole.
- A line that only moved in or out, because a block was wrapped in an `if` or
  taken out of one, is shown once, with a dot for a sign and the added
  indentation marked. **Hide spacing changes** shows these as unchanged.
- **Unified** puts old lines above new ones and **Split** puts them side by
  side.
- Unchanged stretches fold to three lines either side of a change and open on
  a click.
- The arrows, or `j` and `k`, step through the changes. The list on the left
  goes to a file.

The summary says how many lines were edited in place, how many are new or
gone, and what a line diff of the same commits counts.

## How it works

`src/main.rs` asks git for the two versions of each file that changed, as a
pull request would compare them (the head against the commit it branched
from), and calls `inkdiff::diff` on each pair. `src/rows.rs` turns the edits
into rows: lines that share text the diff left in place go on the same row,
and the lines between two such rows are paired in order. The rows are written
as JSON into `src/page.html`, which draws the rest in the browser. It needs
`git` on the path and has no dependency other than inkdiff.

## Limits

- Files that are not UTF-8 text, and submodules, are listed but not compared.
- A line that moved to another place is shown as removed there and added here.
- There is no syntax colouring.

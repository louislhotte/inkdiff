# strata

Shows when every passage of a file was written, from the history git keeps of
it. Each revision is compared with the one before by `inkdiff::diff`, and the
edits are woven into one sequence that holds every revision at once.

![PEP 8, from 2001 to 2025](screenshots/overview.png)

The screenshots are PEP 8, the Python style guide: 147 revisions from July 2001
to April 2025, 11 MB of text in all, compared in about 33 ms on an Apple M4
Max. 35% of the guide as it stands was written by the end of 2005.

```sh
cd demos/strata
cargo run --release -- --repo ../.. src/diff.rs    # a file of this repository
open strata.html
```

For the page in the screenshots:

```sh
git clone https://github.com/python/peps
cargo run --release -- --repo peps peps/pep-0008.rst
```

## What the page does

| | |
|---|---|
| ![A revision, with what it wrote and what it removed](screenshots/revision.png) | ![A day of work on a source file, in a dark theme](screenshots/short-dark.png) |

- The chart is the size of the file over time, in characters, split by when
  they were written, the oldest at the bottom. Text that is removed leaves its
  band; text that is added goes to the band of its time.
- Under it is the file at one revision. Every passage is underlined in the
  colour of its age. Hover one for the commit that wrote it, click it to go to
  that revision.
- What the revision itself wrote is highlighted, and **Show removed text**
  adds what it removed, struck through.
- Drag across the chart, use the arrow keys or the list on the left to move
  through the history. **Play** runs it from the start.

Age is cut into at most six stretches, of whole years when the history is long
enough and of hours when it is a day's work.

## How it works

`src/main.rs` asks git for every version of the file, following renames, and
calls `inkdiff::diff` on each with the one before. `src/weave.rs` keeps all the
text the file ever held as one sequence of pieces, each with the revision that
wrote it and the revision that removed it: text a diff leaves in place keeps
its date, inserted text gets the date of its revision, deleted text is marked
and stays where it was. The pieces alive at a revision, read in order, are the
file as it was then. The pieces are written as JSON into `src/page.html`, which
draws the rest in the browser. It needs `git` on the path and has no dependency
other than inkdiff.

Where branches were merged, the history is that of the branch they were merged
into, and what a merge brought in is one revision, named by the first line of
the merge's message body when it has one (the title of a pull request). A
commit dated before the one it follows is shown at that one's date.

## Limits

- Text that was moved, or removed and written again, counts as new.
- A passage is dated by the last revision that wrote those characters, so a
  line that was reflowed keeps its date and a line that was retyped does not.
- All revisions are read into memory; a file with thousands of long revisions
  makes a large page.

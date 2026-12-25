//! Writes a page to review what changed between two commits of a git
//! repository: every file, line against line, with inkdiff marking the part
//! of each line that changed.

mod rows;

use inkdiff::diff;
use rows::{Line, Row, rows, text_of};
use std::fmt::Write as _;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

const PAGE: &str = include_str!("page.html");
const DATA_SLOT: &str = "/*DATA*/";

const USAGE: &str = "\
usage: review [BASE HEAD] [--repo DIR] [--title TEXT] [--out FILE]

Compares HEAD with the commit it branched from BASE at, as a pull request
does. Without BASE and HEAD, reviews the last branch merged into the current
one. DIR is the repository, by default the current directory.";

struct Job {
    repo: String,
    range: Option<(String, String)>,
    title: Option<String>,
    out: String,
}

fn job(args: &[String]) -> Result<Job, String> {
    let mut job = Job {
        repo: ".".to_string(),
        range: None,
        title: None,
        out: "review.html".to_string(),
    };
    let mut commits = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().cloned().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--repo" => job.repo = value()?,
            "--title" => job.title = Some(value()?),
            "--out" => job.out = value()?,
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            commit => commits.push(commit.to_string()),
        }
    }
    job.range = match &commits[..] {
        [] => None,
        [base, head] => Some((base.clone(), head.clone())),
        _ => return Err("give two commits, or none".to_string()),
    };
    Ok(job)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let job = match job(&args) {
        Ok(job) => job,
        Err(message) => {
            eprintln!("review: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let written = review(&job).and_then(|(json, summary)| {
        std::fs::write(&job.out, PAGE.replacen(DATA_SLOT, &json, 1))
            .map_err(|e| format!("{}: {e}", job.out))?;
        Ok(summary)
    });
    match written {
        Ok(summary) => {
            println!("{summary}, wrote {}", job.out);
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("review: {message}");
            ExitCode::FAILURE
        }
    }
}

fn git(repo: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn git_line(repo: &str, args: &[&str]) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&git(repo, args)?)
        .trim()
        .to_string())
}

/// A file of the comparison: its status letter, its path, and the path it
/// had before when it was renamed.
type Changed = (char, String, Option<String>);

/// Parses `git diff --name-status -z`: a status, then one path, or two for a
/// rename or a copy, each ended by a NUL.
fn changed_files(listing: &str) -> Vec<Changed> {
    let mut fields = listing.split('\0').filter(|field| !field.is_empty());
    let mut files = Vec::new();
    while let (Some(status), Some(path)) = (fields.next(), fields.next()) {
        let status = status.chars().next().unwrap_or('M');
        match status {
            'R' | 'C' => files.extend(
                fields
                    .next()
                    .map(|new| (status, new.to_string(), Some(path.to_string()))),
            ),
            _ => files.push((status, path.to_string(), None)),
        }
    }
    files
}

fn review(job: &Job) -> Result<(String, String), String> {
    let repo = job.repo.as_str();
    let (base, head) = match &job.range {
        Some(range) => range.clone(),
        None => {
            let merge = git_line(repo, &["log", "--merges", "-1", "--format=%H"])?;
            if merge.is_empty() {
                return Err("no merge to review here: give BASE and HEAD".to_string());
            }
            (format!("{merge}^1"), format!("{merge}^2"))
        }
    };
    let fork = git_line(repo, &["merge-base", &base, &head])?;
    let head = git_line(repo, &["rev-parse", &format!("{head}^{{commit}}")])?;
    let short = |commit: &str| git_line(repo, &["rev-parse", "--short", commit]);
    let name = |given: bool, text: &str, commit: &str| {
        if given {
            Ok(text.to_string())
        } else {
            short(commit)
        }
    };
    let given = job.range.as_ref();

    let mut out = String::from("{\"title\":");
    let subject = git_line(repo, &["log", "-1", "--format=%s", &head])?;
    quote(&mut out, job.title.as_deref().unwrap_or(&subject));
    for (key, text, commit) in [
        ("base", given.map(|r| &r.0), &fork),
        ("head", given.map(|r| &r.1), &head),
    ] {
        write!(out, ",\"{key}\":{{\"name\":").unwrap();
        quote(
            &mut out,
            &name(text.is_some(), text.map_or("", |t| t), commit)?,
        );
        out.push_str(",\"hash\":");
        quote(&mut out, &short(commit)?);
        out.push('}');
    }

    out.push_str(",\"commits\":[");
    let log = git_line(
        repo,
        &[
            "log",
            "--reverse",
            "--format=%h%x09%as%x09%s",
            &format!("{fork}..{head}"),
        ],
    )?;
    for (i, commit) in log.lines().enumerate() {
        out.push_str(if i > 0 { ",[" } else { "[" });
        // Hash, date and subject; a commit can have no subject.
        let mut fields = commit.splitn(3, '\t');
        for n in 0..3 {
            if n > 0 {
                out.push(',');
            }
            quote(&mut out, fields.next().unwrap_or_default());
        }
        out.push(']');
    }

    // What `git diff` would count, to set beside what the rows show.
    let numstat = git_line(repo, &["diff", "--numstat", "-M", &fork, &head])?;
    let column = |n: usize| -> usize {
        numstat
            .lines()
            .filter_map(|line| line.split('\t').nth(n)?.parse::<usize>().ok())
            .sum()
    };
    write!(
        out,
        "],\"git\":{{\"added\":{},\"deleted\":{}}}",
        column(0),
        column(1)
    )
    .unwrap();

    out.push_str(",\"files\":[");
    let listing = git(repo, &["diff", "--name-status", "-z", "-M", &fork, &head])?;
    let files = changed_files(&String::from_utf8_lossy(&listing));
    let (mut spent, mut bytes) = (Duration::ZERO, 0);
    for (i, (status, path, from)) in files.iter().enumerate() {
        // What git cannot show as UTF-8 text is listed and not compared: a
        // binary file, a submodule, a path that is not UTF-8 itself.
        let show = |commit: &str, path: &str| {
            let shown = git(repo, &["cat-file", "blob", &format!("{commit}:{path}")]).ok();
            shown.and_then(|bytes| String::from_utf8(bytes).ok())
        };
        let old = match status {
            'A' => Some(String::new()),
            _ => show(&fork, from.as_ref().unwrap_or(path)),
        };
        let new = match status {
            'D' => Some(String::new()),
            _ => show(&head, path),
        };
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"path\":");
        quote(&mut out, path);
        if let Some(from) = from {
            out.push_str(",\"from\":");
            quote(&mut out, from);
        }
        write!(out, ",\"status\":\"{status}\"").unwrap();
        let (Some(old), Some(new)) = (old, new) else {
            out.push_str(",\"binary\":true}");
            continue;
        };
        let start = Instant::now();
        let edits = diff(&old, &new);
        spent += start.elapsed();
        bytes += old.len() + new.len();
        let rows = rows(&edits);
        out.push_str(",\"rows\":[");
        for (n, row) in rows.iter().enumerate() {
            if n > 0 {
                out.push(',');
            }
            row_json(&mut out, row);
        }
        out.push(']');
        // Every line reads the same, yet the files differ: one of them ends
        // with a line break and the other does not.
        if old != new && rows.iter().all(|row| matches!(row, Row::Same(_))) {
            out.push_str(",\"ending\":true");
        }
        out.push('}');
    }
    write!(
        out,
        "],\"micros\":{},\"bytes\":{bytes}}}",
        spent.as_micros()
    )
    .unwrap();

    let summary = format!(
        "compared {} files, {bytes} bytes, in {:.2} ms",
        files.len(),
        spent.as_secs_f64() * 1000.0
    );
    Ok((out, summary))
}

/// `"text"` for a line that did not change, `[1, old, new]` for a line that
/// did (`[4, old, new]` when only its spacing did), `[2, old]` for a line
/// removed and `[3, new]` for a line added.
fn row_json(out: &mut String, row: &Row) {
    match row {
        Row::Same(line) => quote(out, &text_of(line)),
        Row::Changed {
            old,
            new,
            spacing_only,
        } => {
            out.push_str(if *spacing_only { "[4," } else { "[1," });
            line_json(out, old);
            out.push(',');
            line_json(out, new);
            out.push(']');
        }
        Row::Deleted(line) | Row::Inserted(line) => {
            out.push_str(if matches!(row, Row::Deleted(_)) {
                "[2,"
            } else {
                "[3,"
            });
            line_json(out, line);
            out.push(']');
        }
    }
}

/// The spans of a line as strings that alternate between text that stayed
/// and text that changed, starting with text that stayed.
fn line_json(out: &mut String, line: &Line) {
    out.push('[');
    let mut changed = false;
    for (i, span) in line.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if span.changed != changed {
            out.push_str("\"\",");
        }
        quote(out, span.text);
        changed = !span.changed;
    }
    out.push(']');
}

/// A JSON string that is also safe inside a `<script>` element.
fn quote(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '<' => out.push_str("\\u003c"),
            c if c < ' ' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkdiff::Diff::{Delete, Equal, Insert};

    fn json(edits: &[inkdiff::Diff]) -> String {
        let mut out = String::new();
        for row in rows(edits) {
            row_json(&mut out, &row);
        }
        out
    }

    #[test]
    fn rows_are_written_by_kind() {
        assert_eq!(json(&[Equal("a\n")]), r#""a""#);
        assert_eq!(json(&[Delete("a\n")]), r#"[2,["","a"]]"#);
        assert_eq!(json(&[Insert("a\n")]), r#"[3,["","a"]]"#);
        assert_eq!(
            json(&[Equal("let x = "), Delete("1"), Insert("2"), Equal(";\n")]),
            r#"[1,["let x = ","1",";"],["let x = ","2",";"]]"#
        );
        assert_eq!(
            json(&[Insert("  "), Equal("run();\n")]),
            r#"[4,["run();"],["","  ","run();"]]"#
        );
    }

    #[test]
    fn spans_alternate_even_when_two_kept_ones_meet() {
        let edits = [
            Equal("a "),
            Insert("new "),
            Equal("b"),
            Delete(" old"),
            Equal("\n"),
        ];
        assert_eq!(
            json(&edits),
            r#"[1,["a ","","b"," old"],["a ","new ","b"]]"#
        );
    }

    #[test]
    fn name_status_lists_renames_with_both_paths() {
        let files = changed_files("M\0src/a.rs\0R087\0src/old.rs\0src/new.rs\0A\0b.txt\0");
        assert_eq!(
            files,
            [
                ('M', "src/a.rs".to_string(), None),
                (
                    'R',
                    "src/new.rs".to_string(),
                    Some("src/old.rs".to_string())
                ),
                ('A', "b.txt".to_string(), None),
            ]
        );
    }

    #[test]
    fn two_commits_or_none() {
        assert!(job(&["main".to_string()]).is_err());
        assert!(job(&["--repo".to_string()]).is_err());
        assert!(job(&[]).unwrap().range.is_none());
    }

    #[test]
    fn the_page_has_one_slot_for_the_data() {
        assert_eq!(PAGE.matches(DATA_SLOT).count(), 1);
    }

    /// Makes a repository with a branch that edits, renames, adds and removes
    /// files, and reviews it.
    #[test]
    fn a_branch_of_a_real_repository_is_reviewed() {
        let dir = std::env::temp_dir().join(format!("inkdiff-review-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = dir.to_str().unwrap();
        let run = |args: &[&str]| {
            let identity = [
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
            ];
            git(repo, &[&identity[..], args].concat()).unwrap()
        };
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();

        run(&["init", "--quiet", "--initial-branch=main"]);
        write("kept.txt", "one\ntwo\nthree\n");
        write("gone.txt", "bye\n");
        write("ending.txt", "x\ny");
        write("moved.txt", "a\nb\nc\nd\ne\nf\ng\nh\n");
        std::fs::write(dir.join("image.bin"), [0xff, 0xfe, 0x00]).unwrap();
        run(&["add", "."]);
        run(&["commit", "--quiet", "-m", "start"]);
        run(&["checkout", "--quiet", "-b", "topic"]);
        write("ending.txt", "x\ny\n");
        run(&["add", "ending.txt"]);
        run(&["commit", "--quiet", "--allow-empty-message", "-m", ""]);
        write("kept.txt", "one\n2\nthree\n");
        write("added.txt", "hello\n");
        std::fs::remove_file(dir.join("gone.txt")).unwrap();
        std::fs::rename(dir.join("moved.txt"), dir.join("renamed.txt")).unwrap();
        std::fs::write(dir.join("image.bin"), [0xff, 0xfe, 0x01]).unwrap();
        run(&["add", "-A"]);
        let start = String::from_utf8(run(&["rev-parse", "HEAD"])).unwrap();
        let submodule = format!("160000,{},sub", start.trim());
        run(&["update-index", "--add", "--cacheinfo", &submodule]);
        run(&["commit", "--quiet", "-m", "change \"things\""]);

        let job = Job {
            repo: repo.to_string(),
            range: Some(("main".to_string(), "topic".to_string())),
            title: None,
            out: String::new(),
        };
        let (json, _) = review(&job).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(
            json.starts_with(r#"{"title":"change \"things\"","base":{"name":"main","hash":""#),
            "{json}"
        );
        assert!(
            json.contains(r#"{"path":"added.txt","status":"A","rows":[[3,["","hello"]]]}"#),
            "{json}"
        );
        assert!(
            json.contains(r#"{"path":"gone.txt","status":"D","rows":[[2,["","bye"]]]}"#),
            "{json}"
        );
        assert!(
            json.contains(r#"{"path":"image.bin","status":"M","binary":true}"#),
            "{json}"
        );
        assert!(
            json.contains(
                r#"{"path":"kept.txt","status":"M","rows":["one",[1,["","two"],["","2"]],"three"]}"#
            ),
            "{json}"
        );
        assert!(
            json.contains(
                r#"{"path":"renamed.txt","from":"moved.txt","status":"R","rows":["a","b""#
            ),
            "{json}"
        );
        assert!(
            json.contains(r#"{"path":"ending.txt","status":"M","rows":["x","y"],"ending":true}"#),
            "{json}"
        );
        assert!(
            json.contains(r#"{"path":"sub","status":"A","binary":true}"#),
            "{json}"
        );
        assert!(
            json.contains(r#"",""],[""#),
            "a commit without a subject keeps its three fields: {json}"
        );
        assert!(json.contains(r#""git":{"added":4,"deleted":3}"#), "{json}");
    }
}

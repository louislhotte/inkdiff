//! Writes a page that shows when every passage of a file was written, from
//! the history git keeps of it.

mod weave;

use inkdiff::diff;
use std::fmt::Write as _;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};
use weave::Weave;

const PAGE: &str = include_str!("page.html");
const DATA_SLOT: &str = "/*DATA*/";

const USAGE: &str = "\
usage: strata FILE [--repo DIR] [--out FILE]

FILE is a path inside the git repository DIR, by default the current
directory. Its history is followed through renames.";

struct Job {
    repo: String,
    file: String,
    out: String,
}

fn job(args: &[String]) -> Result<Job, String> {
    let (mut repo, mut out) = (".".to_string(), "strata.html".to_string());
    let mut files = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().cloned().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--repo" => repo = value()?,
            "--out" => out = value()?,
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            file => files.push(file.to_string()),
        }
    }
    match <[String; 1]>::try_from(files) {
        Ok([file]) => Ok(Job { repo, file, out }),
        Err(_) => Err("give one file".to_string()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let job = match job(&args) {
        Ok(job) => job,
        Err(message) => {
            eprintln!("strata: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let written = strata(&job).and_then(|(json, summary)| {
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
            eprintln!("strata: {message}");
            ExitCode::FAILURE
        }
    }
}

fn git(repo: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

struct Revision {
    hash: String,
    /// Seconds since 1970 on the author's clock, or the time of the revision
    /// before when that is later: a commit can be dated before the one it
    /// follows, and the page needs time to go one way.
    time: u64,
    subject: String,
    text: String,
}

/// The versions of the file, oldest first, leaving out commits that did not
/// change its text, such as a rename. Where branches were merged, the
/// history is that of the branch they were merged into, and what a merge
/// brought in is one revision.
fn revisions(repo: &str, file: &str) -> Result<Vec<Revision>, String> {
    // Each commit is a NUL, then hash, time, parents, subject and message
    // body, then an SOH, then the name the file had in that commit on a line
    // of its own.
    let log = git(
        repo,
        &[
            "-c",
            "core.quotePath=false",
            "log",
            "--follow",
            "--first-parent",
            "--diff-merges=first-parent",
            "--format=%x00%H%x09%at%x09%P%x09%s%x09%b%x01",
            "--name-only",
            "--",
            file,
        ],
    )?;
    let mut revisions: Vec<Revision> = Vec::new();
    for commit in log
        .split('\0')
        .filter(|commit| !commit.trim().is_empty())
        .rev()
    {
        let (header, names) = commit.split_once('\x01').unwrap_or((commit, ""));
        let mut header = header.splitn(5, '\t');
        let path = names.lines().rfind(|line| !line.is_empty());
        let (Some(hash), Some(time), Some(path)) = (header.next(), header.next(), path) else {
            continue;
        };
        // A merge is named by what it brought in when its message says so,
        // as the title of a pull request does, and not by "Merge ...".
        let merge = header.next().is_some_and(|parents| parents.contains(' '));
        let subject = header.next().unwrap_or_default();
        let body = header
            .next()
            .unwrap_or_default()
            .lines()
            .find(|line| !line.trim().is_empty());
        let subject = body.filter(|_| merge).unwrap_or(subject);
        // A commit that removed the file leaves it empty.
        let text = git(repo, &["cat-file", "blob", &format!("{hash}:{path}")]).unwrap_or_default();
        if revisions.last().is_none_or(|last| last.text != text) {
            let earliest = revisions.last().map_or(0, |last| last.time);
            revisions.push(Revision {
                hash: hash.chars().take(8).collect(),
                time: time.parse().unwrap_or(0).max(earliest),
                subject: subject.trim().to_string(),
                text,
            });
        }
    }
    if revisions.is_empty() {
        return Err(format!("git has no history of {file}"));
    }
    Ok(revisions)
}

fn strata(job: &Job) -> Result<(String, String), String> {
    let revisions = revisions(&job.repo, &job.file)?;
    let mut weave = Weave::default();
    let (mut spent, mut bytes) = (Duration::ZERO, 0);
    let mut before = "";
    for revision in &revisions {
        let start = Instant::now();
        let edits = diff(before, &revision.text);
        spent += start.elapsed();
        bytes += before.len() + revision.text.len();
        weave.push(&edits);
        before = &revision.text;
    }

    let mut out = String::from("{\"file\":");
    quote(&mut out, &job.file);
    write!(
        out,
        ",\"micros\":{},\"bytes\":{bytes},\"revisions\":[",
        spent.as_micros()
    )
    .unwrap();
    for (i, revision) in revisions.iter().enumerate() {
        out.push_str(if i > 0 { ",[" } else { "[" });
        quote(&mut out, &revision.hash);
        write!(out, ",{},", revision.time).unwrap();
        quote(&mut out, &revision.subject);
        out.push(']');
    }
    // A piece is `[born, died, "text"]`, with -1 for text that is still there.
    out.push_str("],\"pieces\":[");
    for (i, piece) in weave.pieces.iter().enumerate() {
        let died = piece.died.map_or(-1, |died| died as i64);
        write!(
            out,
            "{}[{},{died},",
            if i > 0 { "," } else { "" },
            piece.born
        )
        .unwrap();
        quote(&mut out, piece.text);
        out.push(']');
    }
    out.push_str("]}");

    let summary = format!(
        "compared {} revisions, {bytes} bytes, in {:.2} ms",
        revisions.len(),
        spent.as_secs_f64() * 1000.0
    );
    Ok((out, summary))
}

/// A JSON string that is also safe inside a `<script>` element.
fn quote(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '<' => out.push_str("\\u003c"),
            '\n' => out.push_str("\\n"),
            c if c < ' ' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_file() {
        assert!(job(&[]).is_err());
        assert!(job(&["a".to_string(), "b".to_string()]).is_err());
        assert!(job(&["a".to_string(), "--out".to_string()]).is_err());
        let job = job(&[
            "notes.md".to_string(),
            "--repo".to_string(),
            "/tmp/x".to_string(),
        ])
        .unwrap();
        assert_eq!(
            (job.file.as_str(), job.repo.as_str(), job.out.as_str()),
            ("notes.md", "/tmp/x", "strata.html")
        );
    }

    #[test]
    fn the_page_has_one_slot_for_the_data() {
        assert_eq!(PAGE.matches(DATA_SLOT).count(), 1);
    }

    /// Makes a repository where a file is written, edited, renamed without a
    /// change, and edited again, and reads its history back.
    #[test]
    fn the_history_of_a_file_is_followed_through_a_rename() {
        let dir = std::env::temp_dir().join(format!("inkdiff-strata-test-{}", std::process::id()));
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
        let commit = |name: &str, text: &str, date: &str, subject: &str| {
            std::fs::write(dir.join(name), text).unwrap();
            run(&["add", "-A"]);
            run(&["commit", "--quiet", "--date", date, "-m", subject]);
        };

        run(&["init", "--quiet"]);
        let filler = "A line that stays the same from one commit to the next.\n".repeat(8);
        commit(
            "guide.txt",
            &format!("{filler}Use tabs.\n"),
            "2001-07-05T12:00:00Z",
            "first draft",
        );
        commit(
            "guide.txt",
            &format!("{filler}Use 4 spaces.\n"),
            "2013-08-01T12:00:00Z",
            "spaces, \"not\" tabs",
        );
        run(&["mv", "guide.txt", "style.txt"]);
        run(&[
            "commit",
            "--quiet",
            "--date",
            "2016-01-01T12:00:00Z",
            "-m",
            "new name",
        ]);
        commit(
            "style.txt",
            &format!("{filler}Use 4 spaces.\nLimit lines.\n"),
            "2020-02-02T12:00:00Z",
            "line length",
        );
        // A branch that is merged counts once, under what the merge says it
        // brought in.
        run(&["checkout", "--quiet", "-b", "side"]);
        commit(
            "style.txt",
            &format!("{filler}Use 4 spaces.\nLimit lines to 79.\n"),
            "2019-01-01T12:00:00Z",
            "on the side",
        );
        run(&["checkout", "--quiet", "-"]);
        commit("other.txt", "x\n", "2020-03-03T12:00:00Z", "elsewhere");
        run(&[
            "merge",
            "--quiet",
            "--no-ff",
            "side",
            "-m",
            "Merge branch side",
            "-m",
            "Say how long a line is",
        ]);

        let job = Job {
            repo: repo.to_string(),
            file: "style.txt".to_string(),
            out: String::new(),
        };
        let (json, summary) = strata(&job).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(summary.starts_with("compared 4 revisions"), "{summary}");
        assert!(
            json.starts_with(r#"{"file":"style.txt","micros":"#),
            "{json}"
        );
        for revision in [
            r#",994334400,"first draft"]"#,
            r#",1375358400,"spaces, \"not\" tabs"]"#,
            r#",1580644800,"line length"]"#,
        ] {
            assert!(json.contains(revision), "{revision} in {json}");
        }
        assert!(!json.contains("new name"), "{json}");
        assert!(!json.contains("on the side"), "{json}");
        assert!(
            json.contains(r#","Say how long a line is"]],"pieces""#),
            "{json}"
        );
        assert!(
            json.contains(
                r#"[0,1,"tab"],[1,-1,"4 space"],[0,-1,"s.\n"],[2,-1,"Limit lines"],[3,-1," to 79"],[2,-1,".\n"]]}"#
            ),
            "{json}"
        );
    }
}

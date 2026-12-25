//! Writes a redline of two versions of a document as one HTML page.

mod paragraphs;

use inkdiff::{Diff, diff};
use paragraphs::{Kind, Paragraph, Start, paragraphs, text};
use std::fmt::Write as _;
use std::process::ExitCode;
use std::time::Instant;

const PAGE: &str = include_str!("page.html");
const DATA_SLOT: &str = "/*DATA*/";

const USAGE: &str = "\
usage: redline [OLD NEW] [--title TEXT] [--old-label TEXT] [--new-label TEXT] [--out FILE]

OLD and NEW are text files with one paragraph per line. Lines that start with
# are headings, and indentation nests a paragraph under the one above it.
Without OLD and NEW, the two versions of H.R. 3935 kept in data/ are compared.";

struct Job {
    old: String,
    new: String,
    title: String,
    old_label: String,
    new_label: String,
    out: String,
}

fn job(args: &[String]) -> Result<Job, String> {
    let mut files = Vec::new();
    let mut flags = std::collections::HashMap::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--title" | "--old-label" | "--new-label" | "--out" => {
                let value = args.next().ok_or(format!("{arg} needs a value"))?;
                flags.insert(arg.as_str(), value.clone());
            }
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            file => files.push(file),
        }
    }
    let read = |path: &str| std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"));
    let (old, new, title, old_label, new_label) = match files[..] {
        [] => (
            include_str!("../data/hr3935-introduced.txt").to_string(),
            include_str!("../data/hr3935-engrossed.txt").to_string(),
            "H.R. 3935, Securing Growth and Robust Leadership in American Aviation Act",
            "Introduced in the House, June 9, 2023 (773 pages in print)",
            "Passed by the House, July 20, 2023 (928 pages in print)",
        ),
        [old, new] => (read(old)?, read(new)?, "Redline", old, new),
        _ => return Err("give two files, or none".to_string()),
    };
    let flag = |name: &str, default: &str| flags.get(name).cloned().unwrap_or(default.to_string());
    Ok(Job {
        old,
        new,
        title: flag("--title", title),
        old_label: flag("--old-label", old_label),
        new_label: flag("--new-label", new_label),
        out: flag("--out", "redline.html"),
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let job = match job(&args) {
        Ok(job) => job,
        Err(message) => {
            eprintln!("redline: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };

    let start = Instant::now();
    let edits = diff(&job.old, &job.new);
    let micros = start.elapsed().as_micros();

    let page = PAGE.replacen(DATA_SLOT, &json(&job, &edits, micros), 1);
    if let Err(e) = std::fs::write(&job.out, page) {
        eprintln!("redline: {}: {e}", job.out);
        return ExitCode::FAILURE;
    }
    println!(
        "compared {} and {} bytes in {:.1} ms, wrote {}",
        job.old.len(),
        job.new.len(),
        micros as f64 / 1000.0,
        job.out
    );
    ExitCode::SUCCESS
}

fn json(job: &Job, edits: &[Diff], micros: u128) -> String {
    let mut out = String::with_capacity(job.old.len() + job.new.len());
    out.push_str("{\"title\":");
    quote(&mut out, &job.title);
    for (key, label, source) in [
        ("old", &job.old_label, &job.old),
        ("new", &job.new_label, &job.new),
    ] {
        write!(out, ",\"{key}\":{{\"label\":").unwrap();
        quote(&mut out, label);
        write!(out, ",\"bytes\":{}}}", source.len()).unwrap();
    }
    write!(out, ",\"micros\":{micros}").unwrap();
    for (key, wanted) in [
        ("inserted", Diff::Insert as fn(_) -> _),
        ("deleted", Diff::Delete),
    ] {
        let texts = edits
            .iter()
            .filter(|&&edit| edit == wanted(text(&edit)))
            .map(text);
        let (mut count, mut chars, mut words) = (0, 0, 0);
        for text in texts {
            count += 1;
            chars += text.chars().count();
            words += text.split_whitespace().count();
        }
        write!(
            out,
            ",\"{key}\":{{\"edits\":{count},\"chars\":{chars},\"words\":{words}}}"
        )
        .unwrap();
    }
    out.push_str(",\"paragraphs\":[");
    for (i, paragraph) in paragraphs(edits).iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        paragraph_json(&mut out, paragraph);
    }
    out.push_str("]}");
    out
}

/// `[heading, depth, "text"]` when nothing changed, otherwise
/// `[heading, depth, [op, "text", op, "text", ...]]` with op 0 for text in
/// both versions, 1 for inserted and 2 for deleted. A fourth item says the
/// paragraph begins on a new line in one version only: 1 the new, 2 the old.
fn paragraph_json(out: &mut String, paragraph: &Paragraph) {
    write!(out, "[{},{},", paragraph.heading, paragraph.depth).unwrap();
    if paragraph.kind == Kind::Same {
        let whole: String = paragraph.runs.iter().map(text).collect();
        quote(out, &whole);
    } else {
        out.push('[');
        for (i, run) in paragraph.runs.iter().enumerate() {
            let op = match run {
                Diff::Equal(_) => 0,
                Diff::Insert(_) => 1,
                Diff::Delete(_) => 2,
            };
            write!(out, "{}{op},", if i > 0 { "," } else { "" }).unwrap();
            quote(out, text(run));
        }
        out.push(']');
    }
    match paragraph.start {
        Start::Both => {}
        Start::NewOnly => out.push_str(",1"),
        Start::OldOnly => out.push_str(",2"),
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

    #[test]
    fn quote_escapes_what_json_and_html_need() {
        let mut out = String::new();
        quote(&mut out, "a \"b\" \\ </script>\ttab “curly”");
        assert_eq!(
            out,
            "\"a \\\"b\\\" \\\\ \\u003c/script>\\u0009tab “curly”\""
        );
    }

    #[test]
    fn a_paragraph_is_a_string_when_unchanged_and_runs_otherwise() {
        let edits = [
            Diff::Equal("Kept.\n    Not later than "),
            Diff::Delete("1 year"),
            Diff::Insert("180 days"),
            Diff::Equal(".\n"),
        ];
        let mut out = String::new();
        for paragraph in paragraphs(&edits) {
            paragraph_json(&mut out, &paragraph);
        }
        assert_eq!(
            out,
            r#"[0,0,"Kept."][0,1,[0,"Not later than ",2,"1 year",1,"180 days",0,"."]]"#
        );

        let mut out = String::new();
        for paragraph in paragraphs(&[
            Diff::Equal("One"),
            Diff::Insert("\n"),
            Diff::Equal("two.\n"),
        ]) {
            paragraph_json(&mut out, &paragraph);
        }
        assert_eq!(out, r#"[0,0,"One"][0,0,[0,"two."],1]"#);
    }

    #[test]
    fn the_page_has_one_slot_for_the_data() {
        assert_eq!(PAGE.matches(DATA_SLOT).count(), 1);
    }

    #[test]
    fn two_files_or_none() {
        assert!(job(&["only-one.txt".to_string()]).is_err());
        assert!(job(&["--title".to_string()]).is_err());
        let sample = job(&[]).unwrap();
        assert!(sample.title.starts_with("H.R. 3935"));
        assert_eq!(sample.out, "redline.html");
    }
}

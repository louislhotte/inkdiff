use inkdiff::{Diff, diff};

/// Rebuilds both inputs from a diff.
fn rebuild(edits: &[Diff]) -> (String, String) {
    let (mut old, mut new) = (String::new(), String::new());
    for edit in edits {
        match edit {
            Diff::Equal(text) => {
                old.push_str(text);
                new.push_str(text);
            }
            Diff::Delete(text) => old.push_str(text),
            Diff::Insert(text) => new.push_str(text),
        }
    }
    (old, new)
}

#[test]
fn identical_inputs() {
    assert_eq!(diff("", ""), []);
    assert_eq!(diff("abc", "abc"), [Diff::Equal("abc")]);
}

#[test]
fn one_side_empty() {
    assert_eq!(diff("", "abc"), [Diff::Insert("abc")]);
    assert_eq!(diff("abc", ""), [Diff::Delete("abc")]);
}

#[test]
fn nothing_in_common() {
    assert_eq!(
        diff("abc", "xyz"),
        [Diff::Delete("abc"), Diff::Insert("xyz")]
    );
}

#[test]
fn pure_insertion() {
    assert_eq!(
        diff("abc", "abXc"),
        [Diff::Equal("ab"), Diff::Insert("X"), Diff::Equal("c")]
    );
    assert_eq!(diff("abc", "Xabc"), [Diff::Insert("X"), Diff::Equal("abc")]);
    assert_eq!(diff("abc", "abcX"), [Diff::Equal("abc"), Diff::Insert("X")]);
}

#[test]
fn pure_deletion() {
    assert_eq!(
        diff("abXc", "abc"),
        [Diff::Equal("ab"), Diff::Delete("X"), Diff::Equal("c")]
    );
    assert_eq!(diff("Xabc", "abc"), [Diff::Delete("X"), Diff::Equal("abc")]);
    assert_eq!(diff("abcX", "abc"), [Diff::Equal("abc"), Diff::Delete("X")]);
}

#[test]
fn replacement_in_the_middle() {
    assert_eq!(
        diff("the cat sat", "the dog sat"),
        [
            Diff::Equal("the "),
            Diff::Delete("cat"),
            Diff::Insert("dog"),
            Diff::Equal(" sat")
        ],
    );
}

#[test]
fn prefix_and_suffix_do_not_overlap() {
    assert_eq!(diff("aa", "a"), [Diff::Equal("a"), Diff::Delete("a")]);
    assert_eq!(diff("a", "aa"), [Diff::Equal("a"), Diff::Insert("a")]);
    assert_eq!(diff("abab", "ab"), [Diff::Equal("ab"), Diff::Delete("ab")]);
}

#[test]
fn multibyte_text_is_never_split_inside_a_char() {
    // 'é' and 'è' share their first UTF-8 byte.
    assert_eq!(
        diff("café", "cafè"),
        [Diff::Equal("caf"), Diff::Delete("é"), Diff::Insert("è")],
    );
    assert_eq!(
        diff("日本語", "日本人"),
        [Diff::Equal("日本"), Diff::Delete("語"), Diff::Insert("人")],
    );
    assert_eq!(
        diff("a😀b", "a😁b"),
        [
            Diff::Equal("a"),
            Diff::Delete("😀"),
            Diff::Insert("😁"),
            Diff::Equal("b")
        ],
    );
}

#[test]
fn every_diff_rebuilds_its_inputs_and_has_no_empty_edit() {
    let texts = [
        "",
        "a",
        "aa",
        "abc",
        "abXc",
        "xyz",
        "café",
        "cafè",
        "日本語",
        "a😀b",
        "a\nb\n",
    ];
    for old in texts {
        for new in texts {
            let edits = diff(old, new);
            assert_eq!(
                rebuild(&edits),
                (old.to_string(), new.to_string()),
                "{old:?} -> {new:?}"
            );
            for edit in &edits {
                let (Diff::Equal(text) | Diff::Delete(text) | Diff::Insert(text)) = edit;
                assert!(!text.is_empty(), "empty edit in {old:?} -> {new:?}");
            }
        }
    }
}

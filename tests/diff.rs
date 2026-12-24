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
fn separate_edits_are_found() {
    assert_eq!(
        diff("abcXdefYghi", "abcdefZghi"),
        [
            Diff::Equal("abc"),
            Diff::Delete("X"),
            Diff::Equal("def"),
            Diff::Delete("Y"),
            Diff::Insert("Z"),
            Diff::Equal("ghi"),
        ],
    );
    assert_eq!(
        diff("naïve café", "naive cafés"),
        [
            Diff::Equal("na"),
            Diff::Delete("ï"),
            Diff::Insert("i"),
            Diff::Equal("ve café"),
            Diff::Insert("s"),
        ],
    );
}

// The cases of diff-match-patch's testDiffMain that need no timeout.

#[test]
fn dmp_main_simple_insertions_and_deletions() {
    assert_eq!(
        diff("abc", "ab123c"),
        [Diff::Equal("ab"), Diff::Insert("123"), Diff::Equal("c")]
    );
    assert_eq!(
        diff("a123bc", "abc"),
        [Diff::Equal("a"), Diff::Delete("123"), Diff::Equal("bc")]
    );
    assert_eq!(
        diff("abc", "a123b456c"),
        [
            Diff::Equal("a"),
            Diff::Insert("123"),
            Diff::Equal("b"),
            Diff::Insert("456"),
            Diff::Equal("c")
        ],
    );
    assert_eq!(
        diff("a123b456c", "abc"),
        [
            Diff::Equal("a"),
            Diff::Delete("123"),
            Diff::Equal("b"),
            Diff::Delete("456"),
            Diff::Equal("c")
        ],
    );
}

#[test]
fn dmp_main_real_diffs() {
    assert_eq!(diff("a", "b"), [Diff::Delete("a"), Diff::Insert("b")]);
    assert_eq!(
        diff("Apples are a fruit.", "Bananas are also fruit."),
        [
            Diff::Delete("Apple"),
            Diff::Insert("Banana"),
            Diff::Equal("s are a"),
            Diff::Insert("lso"),
            Diff::Equal(" fruit."),
        ],
    );
    assert_eq!(
        diff("ax\t", "\u{0680}x\0"),
        [
            Diff::Delete("a"),
            Diff::Insert("\u{0680}"),
            Diff::Equal("x"),
            Diff::Delete("\t"),
            Diff::Insert("\0")
        ],
    );
    assert_eq!(
        diff("1ayb2", "abxab"),
        [
            Diff::Delete("1"),
            Diff::Equal("a"),
            Diff::Delete("y"),
            Diff::Equal("b"),
            Diff::Delete("2"),
            Diff::Insert("xab"),
        ],
    );
    assert_eq!(
        diff("abcy", "xaxcxabc"),
        [Diff::Insert("xaxcx"), Diff::Equal("abc"), Diff::Delete("y")]
    );
    assert_eq!(
        diff(
            "ABCDa=bcd=efghijklmnopqrsEFGHIJKLMNOefg",
            "a-bcd-efghijklmnopqrs"
        ),
        [
            Diff::Delete("ABCD"),
            Diff::Equal("a"),
            Diff::Delete("="),
            Diff::Insert("-"),
            Diff::Equal("bcd"),
            Diff::Delete("="),
            Diff::Insert("-"),
            Diff::Equal("efghijklmnopqrs"),
            Diff::Delete("EFGHIJKLMNOefg"),
        ],
    );
    assert_eq!(
        diff("a [[Pennsylvania]] and [[New", " and [[Pennsylvania]]"),
        [
            Diff::Insert(" "),
            Diff::Equal("a"),
            Diff::Insert("nd"),
            Diff::Equal(" [[Pennsylvania]]"),
            Diff::Delete(" and [[New"),
        ],
    );
}

/// The fewest chars any diff of `old` and `new` must delete and insert: the
/// chars outside a longest common subsequence, found by brute force.
fn minimal_edit_chars(old: &str, new: &str) -> usize {
    let old: Vec<char> = old.chars().collect();
    let new: Vec<char> = new.chars().collect();
    let mut lcs = vec![vec![0; new.len() + 1]; old.len() + 1];
    for i in 0..old.len() {
        for j in 0..new.len() {
            lcs[i + 1][j + 1] = if old[i] == new[j] {
                lcs[i][j] + 1
            } else {
                lcs[i][j + 1].max(lcs[i + 1][j])
            };
        }
    }
    old.len() + new.len() - 2 * lcs[old.len()][new.len()]
}

/// A small deterministic pseudo-random generator (xorshift64).
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }

    fn text(&mut self, alphabet: &[char], max_len: usize) -> String {
        (0..self.below(max_len + 1))
            .map(|_| alphabet[self.below(alphabet.len())])
            .collect()
    }
}

/// Checks the guarantees `diff` documents, on one pair of inputs.
fn check_guarantees(old: &str, new: &str) {
    let edits = diff(old, new);
    assert_eq!(
        rebuild(&edits),
        (old.to_string(), new.to_string()),
        "{old:?} -> {new:?}"
    );

    let mut edit_chars = 0;
    for edit in &edits {
        let (Diff::Equal(text) | Diff::Delete(text) | Diff::Insert(text)) = edit;
        assert!(!text.is_empty(), "empty edit in {old:?} -> {new:?}");
        if !matches!(edit, Diff::Equal(_)) {
            edit_chars += text.chars().count();
        }
    }
    assert_eq!(
        edit_chars,
        minimal_edit_chars(old, new),
        "not minimal: {old:?} -> {new:?}"
    );

    for pair in edits.windows(2) {
        assert_ne!(
            std::mem::discriminant(&pair[0]),
            std::mem::discriminant(&pair[1]),
            "consecutive edits of one kind in {old:?} -> {new:?}",
        );
    }
}

#[test]
fn random_diffs_are_minimal_and_rebuild_their_inputs() {
    // Small alphabets force repeats, which is where a diff has choices to
    // make. The second mixes 1, 2, 3 and 4 byte chars.
    let alphabets: [&[char]; 3] = [
        &['a', 'b'],
        &['a', 'é', '€', '😀'],
        &['a', 'b', 'c', 'd', '\n'],
    ];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for round in 0..30_000 {
        let alphabet = alphabets[round % alphabets.len()];
        let old = rng.text(alphabet, 24);
        let new = rng.text(alphabet, 24);
        check_guarantees(&old, &new);
    }
}

#[test]
fn random_small_edits_of_a_longer_text_are_minimal() {
    let alphabet = ['a', 'b', 'c', ' ', 'é'];
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for _ in 0..300 {
        let old = rng.text(&alphabet, 400);
        let mut chars: Vec<char> = old.chars().collect();
        for _ in 0..rng.below(8) {
            let at = rng.below(chars.len() + 1);
            if rng.below(2) == 0 || at == chars.len() {
                chars.insert(at, alphabet[rng.below(alphabet.len())]);
            } else {
                chars.remove(at);
            }
        }
        let new: String = chars.into_iter().collect();
        check_guarantees(&old, &new);
    }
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

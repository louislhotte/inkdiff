//! Helpers shared by the integration tests.

use inkdiff::Diff;

/// Checks what every diff of `old` and `new` must satisfy: it rebuilds both
/// inputs, has no empty edit and no two consecutive edits of one kind.
/// Returns the number of chars it deletes and inserts.
pub fn check_invariants(old: &str, new: &str, edits: &[Diff]) -> usize {
    let (mut rebuilt_old, mut rebuilt_new) = (String::new(), String::new());
    let mut edit_chars = 0;
    for edit in edits {
        let (Diff::Equal(text) | Diff::Delete(text) | Diff::Insert(text)) = edit;
        assert!(!text.is_empty(), "empty edit in {old:?} -> {new:?}");
        if !matches!(edit, Diff::Insert(_)) {
            rebuilt_old.push_str(text);
        }
        if !matches!(edit, Diff::Delete(_)) {
            rebuilt_new.push_str(text);
        }
        if !matches!(edit, Diff::Equal(_)) {
            edit_chars += text.chars().count();
        }
    }
    assert_eq!(rebuilt_old, old, "old text of {old:?} -> {new:?}");
    assert_eq!(rebuilt_new, new, "new text of {old:?} -> {new:?}");

    for pair in edits.windows(2) {
        assert_ne!(
            std::mem::discriminant(&pair[0]),
            std::mem::discriminant(&pair[1]),
            "consecutive edits of one kind in {old:?} -> {new:?}",
        );
    }
    edit_chars
}

/// A small deterministic pseudo-random generator (xorshift64).
pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }

    pub fn text(&mut self, alphabet: &[char], max_len: usize) -> String {
        (0..self.below(max_len + 1))
            .map(|_| alphabet[self.below(alphabet.len())])
            .collect()
    }

    /// `text` with up to `max_edits` chars inserted or removed at random.
    pub fn edited(&mut self, text: &str, alphabet: &[char], max_edits: usize) -> String {
        let mut chars: Vec<char> = text.chars().collect();
        for _ in 0..self.below(max_edits + 1) {
            let at = self.below(chars.len() + 1);
            if self.below(2) == 0 || at == chars.len() {
                chars.insert(at, alphabet[self.below(alphabet.len())]);
            } else {
                chars.remove(at);
            }
        }
        chars.into_iter().collect()
    }
}

//! Paragraph deduplication: exact hash plus near-duplicate token-set Jaccard.

use std::collections::HashSet;

const JACCARD_LIMIT: f64 = 0.9;
const NEAR_DUP_WINDOW: usize = 512;

/// FNV-1a 64-bit, deterministic and dependency free.
pub fn fnv1a64(s: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Lower-case, punctuation folded to spaces, whitespace collapsed.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for ch in s.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            space = false;
        } else if !out.is_empty() && !space {
            out.push(' ');
            space = true;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Sorted, deduplicated tokens of the normalized text.
pub fn token_set(s: &str) -> Vec<String> {
    let norm = normalize(s);
    let mut v: Vec<String> = norm.split(' ').map(|t| t.to_string()).collect();
    v.sort();
    v.dedup();
    v
}

pub fn jaccard(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let mut i = 0usize;
    let mut j = 0usize;
    let mut inter = 0usize;
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            inter += 1;
            i += 1;
            j += 1;
        } else if a[i] < b[j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    let union = a.len() + b.len() - inter;
    if union == 0 {
        1.0
    } else {
        inter as f64 / union as f64
    }
}

/// Remembers what was seen and reports duplicates.
#[derive(Debug, Default)]
pub struct Deduper {
    hashes: HashSet<u64>,
    sets: Vec<Vec<String>>,
    dropped: usize,
}

impl Deduper {
    pub fn new() -> Self {
        Self::default()
    }

    /// True when this snippet is an exact or near duplicate of an earlier one.
    pub fn is_duplicate(&mut self, snippet: &str) -> bool {
        let norm = normalize(snippet);
        if norm.is_empty() {
            return false;
        }
        let hash = fnv1a64(&norm);
        if self.hashes.contains(&hash) {
            self.dropped += 1;
            return true;
        }
        let set = token_set(&norm);
        for other in &self.sets {
            if jaccard(other, &set) >= JACCARD_LIMIT {
                self.dropped += 1;
                return true;
            }
        }
        self.hashes.insert(hash);
        if self.sets.len() >= NEAR_DUP_WINDOW {
            self.sets.remove(0);
        }
        self.sets.push(set);
        false
    }

    pub fn dropped(&self) -> usize {
        self.dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_and_known() {
        assert_eq!(fnv1a64(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64("hello"), fnv1a64("hello"));
        assert_ne!(fnv1a64("hello"), fnv1a64("hellp"));
    }

    #[test]
    fn normalize_folds_case_and_punctuation() {
        assert_eq!(normalize("Hallo,  WELT!"), "hallo welt");
        assert_eq!(normalize("   "), "");
    }

    #[test]
    fn exact_duplicates_are_dropped() {
        let mut d = Deduper::new();
        assert!(!d.is_duplicate("Ein Satz über Rust."));
        assert!(d.is_duplicate("Ein Satz über Rust."));
        assert!(d.is_duplicate("ein satz über rust"));
        assert_eq!(d.dropped(), 2);
    }

    #[test]
    fn near_duplicates_with_one_extra_word_are_dropped() {
        let mut d = Deduper::new();
        assert!(!d.is_duplicate(
            "Der Parser liest HTML und entfernt verborgene Elemente zuverlässig."
        ));
        assert!(d.is_duplicate(
            "Der Parser liest HTML und entfernt verborgene Elemente zuverlässig und schnell."
        ));
    }

    #[test]
    fn different_text_survives() {
        let mut d = Deduper::new();
        assert!(!d.is_duplicate("Rust Ownership verhindert Datenrennen."));
        assert!(!d.is_duplicate("Die Anfrage wird per HMAC geprüft."));
        assert_eq!(d.dropped(), 0);
    }

    #[test]
    fn jaccard_edges() {
        assert_eq!(jaccard(&[], &[]), 1.0);
        let a = token_set("aa bb");
        let b = token_set("bb cc");
        assert!((jaccard(&a, &b) - 1.0 / 3.0).abs() < 1e-9);
    }
}
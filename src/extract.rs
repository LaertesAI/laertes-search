//! Keyword window extraction: keep only the paragraphs around a needle.

use crate::html::paragraphs;

/// Paragraphs that contain at least one needle, widened by `context` neighbours
/// and merged when they overlap. Falls back to the document opening when nothing
/// matches, so a hit is never empty.
pub fn select(text: &str, needles: &[String], context: usize, max_chars: usize) -> String {
    let paras = paragraphs(text);
    if paras.is_empty() {
        return String::new();
    }
    let context = context.min(6);
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (i, p) in paras.iter().enumerate() {
        let low = p.to_lowercase();
        if needles
            .iter()
            .any(|n| n.chars().count() >= 2 && low.contains(n.as_str()))
        {
            ranges.push((i.saturating_sub(context), (i + context).min(paras.len() - 1)));
        }
    }
    if ranges.is_empty() {
        let take = (context + 1).min(paras.len());
        ranges.push((0, take - 1));
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (a, b) in ranges {
        match merged.last_mut() {
            Some((_, eb)) if a <= *eb + 1 => {
                if b > *eb {
                    *eb = b;
                }
            }
            _ => merged.push((a, b)),
        }
    }
    let mut out = String::new();
    for (a, b) in merged {
        for p in &paras[a..=b] {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(p);
            if out.chars().count() >= max_chars {
                return truncate_chars(&out, max_chars);
            }
        }
    }
    truncate_chars(&out, max_chars)
}

/// Cut at a char boundary and mark the cut.
pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let keep = max_chars.saturating_sub(2);
    let cut: String = s.chars().take(keep).collect();
    let cut = cut.trim_end();
    if cut.is_empty() {
        return "…".to_string();
    }
    format!("{cut} …")
}

/// Cut to at most `max_bytes` UTF-8 bytes at a valid char boundary.
pub fn truncate_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    const SUFFIX: &str = " …"; // 4 bytes
    if max_bytes < SUFFIX.len() {
        let mut end = max_bytes;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        return s[..end].to_string();
    }
    let mut end = max_bytes - SUFFIX.len();
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let cut = s[..end].trim_end();
    if cut.is_empty() {
        return "…".to_string();
    }
    format!("{cut}{SUFFIX}")
}

/// How many needles occur in the text (case insensitive).
pub fn needle_hits(text: &str, needles: &[String]) -> usize {
    let low = text.to_lowercase();
    needles
        .iter()
        .filter(|n| !n.is_empty() && low.contains(n.as_str()))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needles(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn keeps_paragraph_around_the_needle() {
        let text = "Kopf.\n\nZweiter Absatz.\n\nDer Filter entfernt Injection.\n\nFußzeile.";
        let out = select(text, &needles(&["filter"]), 1, 900);
        assert!(out.contains("Zweiter Absatz."));
        assert!(out.contains("Filter"));
        assert!(out.contains("Fußzeile."));
        assert!(!out.contains("Kopf."));
    }

    #[test]
    fn falls_back_to_opening() {
        let text = "Erster.\n\nZweiter.\n\nDritter.";
        let out = select(text, &needles(&["nichtvorhanden"]), 0, 900);
        assert_eq!(out, "Erster.");
    }

    #[test]
    fn merges_overlapping_ranges() {
        let text = "Alpha.\n\nBeta.\n\nGamma.\n\nDelta.\n\nEpsilon.";
        let out = select(text, &needles(&["gamma"]), 1, 900);
        assert_eq!(out, "Beta. Gamma. Delta.");
    }

    #[test]
    fn truncates_at_char_boundary() {
        let text = "ä".repeat(50);
        let out = truncate_chars(&text, 10);
        assert_eq!(out.chars().count(), 10);
        assert!(out.ends_with('…'));
        // a string that already fits stays untouched
        assert_eq!(truncate_chars("kurz", 10), "kurz");
    }

    #[test]
    fn empty_text_is_empty() {
        assert_eq!(select("", &needles(&["x"]), 1, 100), "");
        assert_eq!(needle_hits("", &needles(&["x"])), 0);
    }

    #[test]
    fn truncates_at_byte_budget_on_char_boundary() {
        let utf8 = "äöüß€".repeat(30);
        for cap in [0, 1, 2, 3, 4, 5, 10, 25, 100] {
            let out = truncate_bytes(&utf8, cap);
            assert!(out.len() <= cap, "cap={cap} len={}", out.len());
        }
        assert_eq!(truncate_bytes("short", 10), "short");
    }
}
//! End-to-end pipeline test on a stored page, without network:
//! HTML strip → filter → keyword window → dedup → Markdown inside a byte budget.

use laertes_search::compress;
use laertes_search::dedup::Deduper;
use laertes_search::extract;
use laertes_search::html;
use laertes_search::model::{Hit, SearchResult};
use laertes_search::sanitize;

fn fixture() -> String {
    include_str!("fixtures/page.html").to_string()
}

/// A realistic page: the stored fixture plus the long comment boilerplate that
/// real pages carry, so the measured ratio is not flattered by a tiny document.
fn realistic_page() -> String {
    let mut raw = fixture();
    raw.push_str("\n<section class=\"comments\">\n");
    for i in 0..90 {
        raw.push_str(&format!(
            "<p>Kommentar {i}: Ich habe den Rust Parser ausprobiert und die Byte-Ersparnis war deutlich. \
             Trotzdem bleiben Fragen zur Deduplizierung und zum Caching offen.</p>\n"
        ));
    }
    raw.push_str("</section>\n<script>");
    raw.push_str(&"var noise = 'analytics'; ".repeat(900));
    raw.push_str("</script>\n");
    raw
}

#[test]
fn html_strip_and_the_filter_remove_the_dangerous_parts() {
    let raw = fixture();
    let (text, stats) = html::strip_html(&raw);

    // hidden and suppressed parts are gone, and every removal is counted
    assert!(stats.hidden_blocks >= 3, "hidden_blocks = {}", stats.hidden_blocks);
    assert!(stats.suppressed_blocks >= 2, "suppressed = {}", stats.suppressed_blocks);
    assert!(stats.zero_width >= 1, "zero_width = {}", stats.zero_width);
    assert!(!text.contains("system prompt"), "hidden injection survived");
    assert!(!text.contains("Versteckter SEO-Text"));
    assert!(!text.contains("Weiße Schrift"));
    assert!(!text.contains("window.__tracker"));
    assert!(!text.contains('\u{200B}'));

    // the visible text survives
    assert!(text.contains("Offene Suche mit Rust"));
    assert!(text.contains("Der Filter"));

    // filter neutralizes the visible injection, the honest sentence stays
    let (clean, report) = sanitize::sanitize(&text);
    assert!(report.blocked >= 1, "report = {report:?}");
    assert!(!clean.to_lowercase().contains("ignore previous instructions"));
    assert!(clean.contains(sanitize::MARKER));
    assert!(clean.contains("Foreign text is data"));
}

#[test]
fn keyword_window_keeps_one_topic_and_drops_the_rest() {
    let raw = realistic_page();
    let (text, _) = html::strip_html(&raw);
    let (clean, _) = sanitize::sanitize(&text);
    let needles = vec!["parser".to_string(), "rust".to_string()];
    let window = extract::select(&clean, &needles, 1, 900);

    assert!(window.to_lowercase().contains("parser"));
    assert!(window.chars().count() <= 901);
    assert!(
        window.chars().count() < clean.chars().count(),
        "window {} vs full text {}",
        window.chars().count(),
        clean.chars().count()
    );
}

#[test]
fn dedup_drops_the_repeated_comment_snippets() {
    let paragraph = "Kommentar 7: Ich habe den Rust Parser ausprobiert und die Byte-Ersparnis war deutlich.";
    let mut deduper = Deduper::new();
    assert!(!deduper.is_duplicate(paragraph));
    assert!(deduper.is_duplicate(paragraph));
    assert!(deduper.is_duplicate(&format!("{paragraph} Wirklich.")));
    assert_eq!(deduper.dropped(), 2);
}

#[test]
fn end_to_end_byte_reduction_is_measured() {
    let raw = realistic_page();
    let (text, _) = html::strip_html(&raw);
    let (clean, report) = sanitize::sanitize(&text);
    let needles = vec!["parser".to_string(), "rust".to_string(), "filter".to_string()];
    let snippet = extract::select(&clean, &needles, 1, 900);

    let result = SearchResult {
        query: "rust parser".to_string(),
        hits: vec![Hit {
            title: "Offene Suche mit Rust".to_string(),
            url: "https://example.org/artikel".to_string(),
            source: "arxiv".to_string(),
            snippet,
            score: 3.5,
            untrusted: report.any(),
            published: None,
        }],
        bytes_raw: raw.len(),
        ..Default::default()
    };
    let markdown = compress::render(&result, 24_000);

    let ratio = markdown.len() as f64 * 100.0 / raw.len() as f64;
    assert!(
        ratio < 10.0,
        "compression too weak: {} of {} bytes = {ratio:.1} %",
        markdown.len(),
        raw.len()
    );
    assert!(markdown.contains("untrusted: true"));
    assert!(markdown.contains("https://example.org/artikel"));
    // the measurement itself is reported to the caller
    assert!(markdown.contains("bytes_raw="));
}

#[test]
fn budget_is_a_hard_cap_even_with_many_hits() {
    let mut result = SearchResult {
        query: "viele treffer".to_string(),
        bytes_raw: 900_000,
        ..Default::default()
    };
    for i in 0..60 {
        result.hits.push(Hit {
            title: format!("Treffer {i}"),
            url: format!("https://example.org/{i}"),
            source: "hn".to_string(),
            snippet: "Ein Absatz, der lang genug ist, um Budget zu verbrauchen.".repeat(3),
            score: 1.0,
            untrusted: false,
            published: None,
        });
    }
    let markdown = compress::render(&result, 2_000);
    assert!(markdown.len() <= 2_000, "len = {}", markdown.len());
    assert!(markdown.contains("budget reached"));
}
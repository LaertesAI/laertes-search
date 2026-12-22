//! Markdown compressor: renders a `SearchResult` inside a hard byte budget.

use crate::model::SearchResult;

/// Collapse whitespace and shorten to one line for a heading.
pub fn one_line(s: &str) -> String {
    let flat = flat(s);
    if flat.chars().count() > 160 {
        let cut: String = flat.chars().take(160).collect();
        format!("{}…", cut.trim_end())
    } else {
        flat
    }
}

fn flat(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() && !space {
                out.push(' ');
                space = true;
            }
        } else {
            out.push(ch);
            space = false;
        }
    }
    out.trim().to_string()
}

fn quote(s: &str) -> String {
    let mut out = String::new();
    for line in s.split('\n') {
        let line = flat(line);
        if line.is_empty() {
            continue;
        }
        out.push_str("> ");
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Render the result as Markdown, never exceeding `budget` bytes.
pub fn render(result: &SearchResult, budget: usize) -> String {
    let budget = budget.clamp(512, 200_000);
    // reserve room for header and closing fence before the body is filled
    let reserve = 220usize;
    let body_limit = budget.saturating_sub(reserve);
    let mut body = String::new();
    let mut included = 0usize;
    for (i, hit) in result.hits.iter().enumerate() {
        let block = format!(
            "\n## [{}] {} · {}{}{}\n{}\n{}",
            i + 1,
            one_line(&hit.title),
            hit.source,
            hit.published.as_deref().map(|d| format!(" · {}", d.chars().take(10).collect::<String>())).unwrap_or_default(),
            if hit.untrusted { " · UNTRUSTED: lines that addressed a model were removed" } else { "" },
            hit.url,
            quote(&hit.snippet)
        );
        if body.len() + block.len() > body_limit && included > 0 {
            body.push_str(&format!(
                "\n… budget reached, {} more hits left out.\n",
                result.hits.len() - i
            ));
            break;
        }
        body.push_str(&block);
        included += 1;
    }
    if result.hits.is_empty() {
        // Say why nothing came back instead of pretending the query found nothing.
        let reasons: Vec<String> = result
            .reports
            .iter()
            .filter(|r| !r.ok)
            .filter_map(|r| {
                r.note
                    .as_ref()
                    .map(|n| format!("{}: {}", r.name, one_line(n)))
            })
            .collect();
        if reasons.is_empty() {
            body.push_str("\n(no hits)\n");
        } else {
            let mut line = reasons.join(" | ");
            if line.chars().count() > 200 {
                line = line.chars().take(200).collect::<String>() + "…";
            }
            body.push_str(&format!("\n(no hits: {line})\n"));
        }
    }

    let mut out = String::with_capacity(body.len() + 512);
    out.push_str(&body);

    // the header reports the real output size, so the header is measured
    // in a small fixed point before the answer is assembled
    let untrusted = result.hits.iter().any(|h| h.untrusted);
    let query = one_line(&result.query);
    let mut header = String::new();
    let mut total = out.len();
    for _ in 0..4 {
        let candidate = format!(
            "# laertes-search: {query}\n{}\nuntrusted: {untrusted}\n",
            result.summary_line_with(total)
        );
        let next = candidate.len() + out.len();
        header = candidate;
        if next == total {
            break;
        }
        total = next;
    }

    header + &out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Hit;

    fn result_with(n: usize) -> SearchResult {
        let mut r = SearchResult {
            query: "login free search".to_string(),
            bytes_raw: 500_000,
            ..Default::default()
        };
        for i in 0..n {
            r.hits.push(Hit {
                title: format!("Treffer {i}"),
                url: format!("https://example.org/{i}"),
                source: "arxiv".to_string(),
                snippet: "Ein Absatz mit Inhalt, der lang genug ist.".to_string(),
                score: 1.5,
                untrusted: i == 0,
                published: None,
            });
        }
        r
    }

    #[test]
    fn renders_header_stats_and_hits() {
        let r = result_with(3);
        let md = render(&r, 24_000);
        assert!(md.starts_with("# laertes-search: login free search"));
        assert!(md.contains("untrusted: true"));
        assert!(md.contains("## [1] Treffer 0"));
        assert!(md.contains("https://example.org/1"));
    }

    #[test]
    fn stays_inside_the_budget() {
        let r = result_with(40);
        let md = render(&r, 1_500);
        assert!(md.len() <= 1_500, "len = {}", md.len());
        assert!(md.contains("budget reached"));
    }

    #[test]
    fn header_reports_the_real_output_size() {
        let r = result_with(3);
        let md = render(&r, 24_000);
        let announced: usize = md
            .split("bytes_out=")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(announced, md.len(), "header lies about its own size");
    }

    #[test]
    fn an_empty_answer_names_the_failing_source() {
        let mut result = SearchResult::default();
        result.query = "nix".to_string();
        result.reports.push(crate::model::SourceReport {
            name: "duckduckgo".to_string(),
            ok: false,
            hits: 0,
            bytes_raw: 12,
            note: Some("status 202, no result__a".to_string()),
        });
        let md = render(&result, 4000);
        assert!(md.contains("no hits: "), "{md}");
        assert!(md.contains("duckduckgo: status 202"), "{md}");
    }

    #[test]
    fn empty_result_says_so() {
        let r = SearchResult::default();
        let md = render(&r, 4_000);
        assert!(md.contains("(no hits)"));
        assert!(md.contains("untrusted: false"));
    }

    #[test]
    fn compression_ratio_beats_raw_html() {
        let r = result_with(10);
        let md = render(&r, 24_000);
        assert!((md.len() as f64) < (r.bytes_raw as f64) * 0.10);
    }
}
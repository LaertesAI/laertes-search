//! Orchestrator: fan out, sanitize, window, dedup, rank, compress.

use crate::compress;
use crate::dedup::Deduper;
use crate::extract;
use crate::fetch;
use crate::model::{Hit, SearchRequest, SearchResult, SourceReport};
use crate::sanitize::{self, FilterReport};
use crate::sources::{self, connectors, Passage, SourceKind};
use std::cmp::Ordering;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// Parallel connectors at once.
const MAX_PARALLEL: usize = 8;
/// Characters kept per hit snippet.
const SNIPPET_CHARS: usize = 900;

/// Run one structured search job. Returns the result and its Markdown rendering.
pub async fn run(req: SearchRequest) -> (SearchResult, String) {
    let started = std::time::Instant::now();
    let client = fetch::client(req.timeout());

    let mut kinds: Vec<SourceKind> = if req.sources.is_empty() {
        SourceKind::of_topic(&req.topic).unwrap_or(&SourceKind::DEFAULT).to_vec()
    } else {
        req.sources
            .iter()
            .filter_map(|s| SourceKind::parse(s))
            .collect()
    };
    if kinds.is_empty() {
        kinds = SourceKind::DEFAULT.to_vec();
    }
    if !req.urls.is_empty() && !kinds.contains(&SourceKind::Rss) {
        kinds.push(SourceKind::Rss);
    }
    kinds.dedup();
    let queried = kinds.clone();

    let sem = Arc::new(Semaphore::new(MAX_PARALLEL));
    let mut set: JoinSet<(SourceKind, sources::Outcome)> = JoinSet::new();
    for kind in kinds {
        let client = client.clone();
        let req = req.clone();
        let sem = sem.clone();
        set.spawn(async move {
            let _permit = sem.acquire_owned().await;
            let outcome = sources::fetch_source(kind, &client, &req).await;
            (kind, outcome)
        });
    }

    let mut reports: Vec<SourceReport> = Vec::new();
    let mut raw: Vec<(SourceKind, Passage)> = Vec::new();
    let mut bytes_raw = 0usize;
    while let Some(joined) = set.join_next().await {
        let (kind, outcome) = match joined {
            Ok(pair) => pair,
            Err(e) => {
                reports.push(SourceReport {
                    name: "task".to_string(),
                    ok: false,
                    hits: 0,
                    bytes_raw: 0,
                    note: Some(e.to_string()),
                });
                continue;
            }
        };
        bytes_raw += outcome.bytes_raw;
        reports.push(SourceReport {
            name: kind.name().to_string(),
            ok: outcome.note.is_none(),
            hits: outcome.passages.len(),
            bytes_raw: outcome.bytes_raw,
            note: outcome.note.clone(),
        });
        for p in outcome.passages {
            raw.push((kind, p));
        }
    }
    reports.sort_by(|a, b| a.name.cmp(&b.name));

    let needles = req.needles();
    let mut dedup = Deduper::new();
    let (mut hits, mut lines_removed) = collect_hits(raw, &req, &needles, &mut dedup);

    let mut fallback_used = false;
    if hits.is_empty() && req.web_fallback {
        fallback_used = true;
        // SearxNG first when configured, DuckDuckGo as the last resort. An empty
        // attempt keeps its reason in the report, so it never reads as "no hits".
        let mut chain: Vec<SourceKind> = Vec::new();
        if connectors::searxng_base().is_some() {
            chain.push(SourceKind::Searxng);
        }
        chain.push(SourceKind::DuckDuckGo);
        for kind in chain {
            if queried.contains(&kind) {
                continue;
            }
            let outcome = connectors::dispatch(kind, &client, &req).await;
            bytes_raw += outcome.bytes_raw;
            let got = !outcome.passages.is_empty();
            let note = outcome
                .note
                .clone()
                .or_else(|| (!got).then(|| "empty answer".to_string()));
            reports.push(SourceReport {
                name: kind.name().to_string(),
                ok: got && note.is_none(),
                hits: outcome.passages.len(),
                bytes_raw: outcome.bytes_raw,
                note,
            });
            if !got {
                continue;
            }
            for p in outcome.passages {
                let (text, removed) = if req.sanitize { sanitize::sanitize(&p.text) } else { (p.text.clone(), FilterReport::default()) };
                lines_removed += removed.blocked;
                let snippet = extract::select(&text, &needles, req.context(), SNIPPET_CHARS);
                if p.title.trim().is_empty() && snippet.trim().is_empty() {
                    continue;
                }
                hits.push(Hit {
                    score: score(&p.title, &snippet, kind, &needles),
                    title: p.title,
                    url: p.url,
                    source: kind.name().to_string(),
                    snippet,
                    untrusted: removed.any(),
                    published: p.published,
                });
            }
            break;
        }
        reports.sort_by(|a, b| a.name.cmp(&b.name));
    }

    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.url.cmp(&b.url))
    });
    hits.truncate(req.max_results() * 4);

    let mut result = SearchResult {
        query: req.query.clone(),
        hits,
        reports,
        bytes_raw,
        bytes_out: 0,
        dedup_dropped: dedup.dropped(),
        lines_removed,
        latency_ms: started.elapsed().as_millis() as u64,
        fallback_used,
    };
    let markdown = compress::render(&result, req.budget());
    result.bytes_out = markdown.len();
    (result, markdown)
}

/// Sanitize, extract snippets, deduplicate, and score raw connector passages.
/// Title-only hits (such as DuckDuckGo or link-only Hacker News items) are preserved;
/// passages are skipped only when both title and snippet are blank.
pub fn collect_hits(
    raw: Vec<(SourceKind, Passage)>,
    req: &SearchRequest,
    needles: &[String],
    dedup: &mut Deduper,
) -> (Vec<Hit>, usize) {
    let mut hits: Vec<Hit> = Vec::new();
    let mut lines_removed = 0usize;

    for (kind, p) in raw {
        let (text, removed) = if req.sanitize {
            sanitize::sanitize(&p.text)
        } else {
            (p.text.clone(), FilterReport::default())
        };
        lines_removed += removed.blocked;
        let snippet = extract::select(&text, needles, req.context(), SNIPPET_CHARS);
        if p.title.trim().is_empty() && snippet.trim().is_empty() {
            continue;
        }
        let dedup_key = if snippet.trim().is_empty() {
            p.title.as_str()
        } else {
            snippet.as_str()
        };
        if req.dedup && dedup.is_duplicate(dedup_key) {
            continue;
        }
        let score = score(&p.title, &snippet, kind, needles);
        hits.push(Hit {
            title: p.title,
            url: p.url,
            source: kind.name().to_string(),
            snippet,
            score,
            untrusted: removed.any(),
            published: p.published,
        });
    }

    (hits, lines_removed)
}

/// Simple, explainable ranking: needle hits in title count double, source prior
/// keeps papers and standards above social posts.
pub fn score(title: &str, snippet: &str, kind: SourceKind, needles: &[String]) -> f64 {
    let t = title.to_lowercase();
    let s = snippet.to_lowercase();
    let mut points = 0.0f64;
    for n in needles {
        if t.contains(n.as_str()) {
            points += 2.0;
        } else if s.contains(n.as_str()) {
            points += 1.0;
        }
    }
    let prior = match kind {
        SourceKind::Arxiv | SourceKind::OpenAlex | SourceKind::Semantic | SourceKind::EuropePmc | SourceKind::Crossref => 1.0,
        SourceKind::Rfc | SourceKind::Mdn => 0.9,
        SourceKind::Wikipedia => 0.7,
        SourceKind::Github | SourceKind::Crates | SourceKind::Pypi => 0.6,
        SourceKind::HackerNews => 0.4,
        SourceKind::Rss => 0.3,
        SourceKind::DuckDuckGo | SourceKind::Searxng => 0.2,
    };
    points + prior
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needles() -> Vec<String> {
        vec!["rust".to_string(), "filter".to_string()]
    }

    #[test]
    fn title_hit_beats_snippet_hit() {
        let a = score("Rust Parser", "", SourceKind::Arxiv, &needles());
        let b = score("Parser", "ein rust parser", SourceKind::Arxiv, &needles());
        assert!(a > b);
    }

    #[test]
    fn source_prior_orders_equally_good_hits() {
        let paper = score("x", "", SourceKind::Arxiv, &[]);
        let post = score("x", "", SourceKind::HackerNews, &[]);
        assert!(paper > post);
    }

    #[test]
    fn empty_needles_give_only_the_prior() {
        assert!((score("x", "", SourceKind::Mdn, &[]) - 0.9).abs() < 1e-9);
    }

    #[test]
    fn keeps_title_only_ddg_and_hn_hits_and_drops_truly_empty() {
        let req: SearchRequest =
            serde_json::from_str(r#"{"query":"rust mcp","dedup":true}"#).unwrap();
        let needles = req.needles();
        let raw = vec![
            (
                SourceKind::DuckDuckGo,
                Passage {
                    title: "Rust MCP Guide".to_string(),
                    url: "https://example.org/ddg".to_string(),
                    text: String::new(),
                    published: None,
                },
            ),
            (
                SourceKind::HackerNews,
                Passage {
                    title: "Show HN: Local Rust MCP Server".to_string(),
                    url: "https://news.ycombinator.com/item?id=42".to_string(),
                    text: "   ".to_string(),
                    published: None,
                },
            ),
            (
                SourceKind::HackerNews,
                Passage {
                    title: "   ".to_string(),
                    url: "https://news.ycombinator.com/item?id=99".to_string(),
                    text: "   ".to_string(),
                    published: None,
                },
            ),
        ];
        let mut dedup = Deduper::new();
        let (hits, _) = collect_hits(raw, &req, &needles, &mut dedup);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "Rust MCP Guide");
        assert_eq!(hits[1].title, "Show HN: Local Rust MCP Server");
    }
}
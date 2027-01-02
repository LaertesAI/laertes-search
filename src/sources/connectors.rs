//! The individual login-free connectors.
//!
//! Every connector builds one URL per source (plus the URLs the request carries
//! for feeds), parses the answer and maps it to `Passage`s. Parsing functions that
//! can be tested without network are pure and public: `parse_arxiv`, `parse_rss`,
//! `parse_duckduckgo`.

use crate::fetch::{self, encode_query};
use crate::html;
use crate::model::SearchRequest;
use crate::sources::{Outcome, Passage, SourceKind};
use serde_json::Value;

const CAP: usize = 2 * 1024 * 1024;

fn clean(s: &str) -> String {
    let (text, _) = html::strip_html(s);
    text
}

fn json(body: &str) -> Option<Value> {
    serde_json::from_str::<Value>(body).ok()
}

fn tag_text<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let start = block.find(&open)?;
    let gt = block[start..].find('>')? + start;
    let close = format!("</{tag}>");
    let end = block[gt..].find(&close)? + gt;
    Some(&block[gt + 1..end])
}

fn blocks<'a>(body: &'a str, open: &str, close: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let p = match rest.find(open) {
            Some(p) => p,
            None => break,
        };
        let after = &rest[p + open.len()..];
        let end = after.find(close).unwrap_or(after.len());
        out.push(&after[..end]);
        if end >= after.len() {
            break;
        }
        rest = &after[end + close.len()..];
    }
    out
}

fn attr(seg: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let key = format!("{name}={quote}");
        if let Some(p) = seg.find(&key) {
            let rest = &seg[p + key.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

/// Percent-decode, needed for DuckDuckGo redirect links.
pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && b[i + 1].is_ascii_hexdigit()
            && b[i + 2].is_ascii_hexdigit()
        {
            if let Ok(hex) = std::str::from_utf8(&b[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub async fn dispatch(
    kind: SourceKind,
    client: &reqwest::Client,
    req: &SearchRequest,
) -> Outcome {
    match kind {
        SourceKind::Arxiv => arxiv(client, req).await,
        SourceKind::OpenAlex => openalex(client, req).await,
        SourceKind::Semantic => semantic(client, req).await,
        SourceKind::EuropePmc => europe_pmc(client, req).await,
        SourceKind::Crossref => crossref(client, req).await,
        SourceKind::Wikipedia => wikipedia(client, req).await,
        SourceKind::Github => github(client, req).await,
        SourceKind::HackerNews => hacker_news(client, req).await,
        SourceKind::Crates => crates_io(client, req).await,
        SourceKind::Pypi => pypi(client, req).await,
        SourceKind::Mdn => mdn(client, req).await,
        SourceKind::Rfc => rfc(client, req).await,
        SourceKind::Rss => rss(client, req).await,
        SourceKind::DuckDuckGo => duckduckgo(client, req).await,
        SourceKind::Searxng => searxng(client, req).await,
    }
}

// ---------------------------------------------------------------- arXiv

pub fn parse_arxiv(body: &str) -> Vec<Passage> {
    let mut out = Vec::new();
    for entry in blocks(body, "<entry>", "</entry>") {
        let url = tag_text(entry, "id").unwrap_or("").trim().to_string();
        if url.is_empty() {
            continue;
        }
        let title = clean(tag_text(entry, "title").unwrap_or(""));
        let text = clean(tag_text(entry, "summary").unwrap_or(""));
        let published = tag_text(entry, "published").map(|s| s.trim().to_string());
        out.push(Passage {
            title: clean_first_line(&title),
            url,
            text,
            published,
        });
    }
    out
}

fn clean_first_line(s: &str) -> String {
    s.split('\n').next().unwrap_or("").trim().to_string()
}

async fn arxiv(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let url = format!(
        "https://export.arxiv.org/api/query?search_query=all:{}&start=0&max_results={}",
        encode_query(&req.query),
        req.max_results()
    );
    match fetch::get(client, &url, CAP).await {
        Ok(f) => {
            let passages = parse_arxiv(&f.body);
            let mut outcome = Outcome {
                passages,
                note: None,
                bytes_raw: f.bytes_raw,
            };
            if outcome.passages.is_empty() {
                outcome.note = Some(format!("status {}, kein <entry>", f.status));
            }
            outcome
        }
        Err(e) => Outcome::failed(e),
    }
}

// ---------------------------------------------------------------- OpenAlex

fn inverted_index(idx: &Value) -> String {
    let mut pairs: Vec<(u64, String)> = Vec::new();
    if let Some(map) = idx.as_object() {
        for (word, positions) in map {
            if let Some(arr) = positions.as_array() {
                for p in arr {
                    if let Some(n) = p.as_u64() {
                        pairs.push((n, word.clone()));
                    }
                }
            }
        }
    }
    pairs.sort_by_key(|(n, _)| *n);
    pairs
        .into_iter()
        .map(|(_, w)| w)
        .collect::<Vec<_>>()
        .join(" ")
}

async fn openalex(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let url = format!(
        "https://api.openalex.org/works?search={}&per_page={}",
        encode_query(&req.query),
        req.max_results()
    );
    match fetch::get(client, &url, CAP).await {
        Ok(f) => {
            let mut outcome = Outcome {
                bytes_raw: f.bytes_raw,
                ..Default::default()
            };
            match json(&f.body) {
                Some(v) => {
                    if let Some(results) = v.get("results").and_then(|r| r.as_array()) {
                        for work in results.iter().take(req.max_results()) {
                            let title = work
                                .get("display_name")
                                .and_then(|t| t.as_str())
                                .unwrap_or("")
                                .to_string();
                            let url = work
                                .get("doi")
                                .and_then(|d| d.as_str())
                                .map(|d| d.to_string())
                                .or_else(|| {
                                    work.get("id")
                                        .and_then(|i| i.as_str())
                                        .map(|i| i.to_string())
                                })
                                .unwrap_or_default();
                            let text = work
                                .get("abstract_inverted_index")
                                .map(inverted_index)
                                .unwrap_or_default();
                            if !url.is_empty() {
                                outcome.passages.push(Passage {
                                    title,
                                    url,
                                    text,
                                    published: work
                                        .get("publication_date")
                                        .and_then(|p| p.as_str())
                                        .map(|p| p.to_string()),
                                });
                            }
                        }
                    }
                    if outcome.passages.is_empty() {
                        outcome.note = Some(format!("status {}, no results", f.status));
                    }
                }
                None => outcome.note = Some("the answer is not JSON".to_string()),
            }
            outcome
        }
        Err(e) => Outcome::failed(e),
    }
}

// ---------------------------------------------------------------- Europe PMC, Crossref

fn text_of(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a.first().and_then(|s| s.as_str()).unwrap_or("").to_string(),
        _ => String::new(),
    }
}

pub fn parse_europe_pmc(v: &Value) -> Vec<Passage> {
    let list = v.pointer("/resultList/result").and_then(|r| r.as_array()).cloned().unwrap_or_default();
    list.iter().filter_map(|r| {
        let (source, id, doi) = (text_of(r, "source"), text_of(r, "id"), text_of(r, "doi"));
        if id.is_empty() {
            return None;
        }
        let url = if doi.is_empty() { format!("https://europepmc.org/article/{source}/{id}") } else { format!("https://doi.org/{doi}") };
        Some(Passage { title: clean(&clean(&text_of(r, "title"))), url, text: clean(&clean(&text_of(r, "abstractText"))), published: Some(text_of(r, "firstPublicationDate")).filter(|d| !d.is_empty()) })
    }).collect()
}

pub fn parse_crossref(v: &Value) -> Vec<Passage> {
    let list = v.pointer("/message/items").and_then(|r| r.as_array()).cloned().unwrap_or_default();
    list.iter().filter_map(|r| {
        let doi = text_of(r, "DOI");
        let date = r.pointer("/issued/date-parts/0").and_then(|d| d.as_array())
            .map(|d| d.iter().filter_map(|n| n.as_u64()).map(|n| format!("{n:02}")).collect::<Vec<_>>().join("-")).filter(|d| !d.is_empty());
        let text = [clean(&clean(&text_of(r, "abstract"))), text_of(r, "container-title")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        (!doi.is_empty()).then(|| Passage { title: clean(&clean(&text_of(r, "title"))), url: format!("https://doi.org/{doi}"), text, published: date })
    }).collect()
}

async fn json_source(client: &reqwest::Client, url: &str, parse: fn(&Value) -> Vec<Passage>) -> Outcome {
    match fetch::get(client, url, CAP).await {
        Ok(f) => {
            let mut outcome = Outcome { bytes_raw: f.bytes_raw, ..Default::default() };
            match json(&f.body) {
                Some(v) => outcome.passages = parse(&v),
                None => outcome.note = Some("the answer is not JSON".to_string()),
            }
            if outcome.passages.is_empty() && outcome.note.is_none() {
                outcome.note = Some(format!("status {}, no results", f.status));
            }
            outcome
        }
        Err(e) => Outcome::failed(e),
    }
}

async fn europe_pmc(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let url = format!("https://www.ebi.ac.uk/europepmc/webservices/rest/search?query={}&format=json&resultType=core&pageSize={}", encode_query(&req.query), req.max_results());
    json_source(client, &url, parse_europe_pmc).await
}

async fn crossref(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let url = format!("https://api.crossref.org/works?query={}&rows={}&select=DOI,title,abstract,issued,container-title", encode_query(&req.query), req.max_results());
    json_source(client, &url, parse_crossref).await
}

// ---------------------------------------------------------------- Semantic Scholar

async fn semantic(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let url = format!(
        "https://api.semanticscholar.org/graph/v1/paper/search?query={}&limit={}&fields=title,abstract,url,year",
        encode_query(&req.query),
        req.max_results()
    );
    match fetch::get(client, &url, CAP).await {
        Ok(f) => {
            let mut outcome = Outcome {
                bytes_raw: f.bytes_raw,
                ..Default::default()
            };
            match json(&f.body) {
                Some(v) => {
                    if let Some(items) = v.get("data").and_then(|d| d.as_array()) {
                        for it in items.iter().take(req.max_results()) {
                            let url = it
                                .get("url")
                                .and_then(|u| u.as_str())
                                .unwrap_or("")
                                .to_string();
                            if url.is_empty() {
                                continue;
                            }
                            outcome.passages.push(Passage {
                                title: it
                                    .get("title")
                                    .and_then(|t| t.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                url,
                                text: it
                                    .get("abstract")
                                    .and_then(|a| a.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                published: it
                                    .get("year")
                                    .and_then(|y| y.as_u64())
                                    .map(|y| y.to_string()),
                            });
                        }
                    }
                    if outcome.passages.is_empty() {
                        outcome.note = Some(format!("status {}, no data", f.status));
                    }
                }
                None => outcome.note = Some("the answer is not JSON".to_string()),
            }
            outcome
        }
        Err(e) => Outcome::failed(e),
    }
}

// ---------------------------------------------------------------- Wikipedia

pub fn wikipedia_url(req: &SearchRequest) -> (String, String) {
    let lang = req.lang_or("en");
    let url = format!(
        "https://{lang}.wikipedia.org/w/api.php?action=query&generator=search&gsrsearch={}&gsrlimit={}&gsrnamespace=0&prop=extracts&exintro=1&explaintext=1&format=json&formatversion=2",
        encode_query(&req.query),
        req.max_results()
    );
    (lang, url)
}

async fn wikipedia(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let (lang, url) = wikipedia_url(req);
    match fetch::get(client, &url, CAP).await {
        Ok(f) => {
            let mut outcome = Outcome {
                bytes_raw: f.bytes_raw,
                ..Default::default()
            };
            match json(&f.body) {
                Some(v) => {
                    if let Some(pages) = v
                        .get("query")
                        .and_then(|q| q.get("pages"))
                        .and_then(|p| p.as_array())
                    {
                        for page in pages.iter().take(req.max_results()) {
                            let title = page
                                .get("title")
                                .and_then(|t| t.as_str())
                                .unwrap_or("")
                                .to_string();
                            let url = page
                                .get("fullurl")
                                .and_then(|u| u.as_str())
                                .map(|u| u.to_string())
                                .unwrap_or_else(|| {
                                    format!(
                                        "https://{lang}.wikipedia.org/?curid={}",
                                        page.get("pageid").and_then(|p| p.as_u64()).unwrap_or(0)
                                    )
                                });
                            let text = page
                                .get("extract")
                                .and_then(|e| e.as_str())
                                .unwrap_or("")
                                .to_string();
                            if !title.is_empty() && !text.is_empty() {
                                outcome.passages.push(Passage {
                                    title,
                                    url,
                                    text,
                                    published: None,
                                });
                            }
                        }
                    }
                    if outcome.passages.is_empty() {
                        outcome.note = Some(format!("status {}, no pages", f.status));
                    }
                }
                None => outcome.note = Some("the answer is not JSON".to_string()),
            }
            outcome
        }
        Err(e) => Outcome::failed(e),
    }
}

// ---------------------------------------------------------------- GitHub

async fn github(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let url = format!(
        "https://api.github.com/search/repositories?q={}&per_page={}",
        encode_query(&req.query),
        req.max_results()
    );
    match fetch::get(client, &url, CAP).await {
        Ok(f) => {
            let mut outcome = Outcome {
                bytes_raw: f.bytes_raw,
                ..Default::default()
            };
            match json(&f.body) {
                Some(v) => {
                    if let Some(items) = v.get("items").and_then(|i| i.as_array()) {
                        for it in items.iter().take(req.max_results()) {
                            let url = it
                                .get("html_url")
                                .and_then(|u| u.as_str())
                                .unwrap_or("")
                                .to_string();
                            if url.is_empty() {
                                continue;
                            }
                            let mut text = it
                                .get("description")
                                .and_then(|d| d.as_str())
                                .unwrap_or("")
                                .to_string();
                            if let Some(stars) = it.get("stargazers_count").and_then(|s| s.as_u64())
                            {
                                text.push_str(&format!(" ⭐ {stars}"));
                            }
                            outcome.passages.push(Passage {
                                title: it
                                    .get("full_name")
                                    .and_then(|t| t.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                url,
                                text,
                                published: it
                                    .get("updated_at")
                                    .and_then(|u| u.as_str())
                                    .map(|u| u.to_string()),
                            });
                        }
                    }
                    if outcome.passages.is_empty() {
                        let hint = if f.status == 403 {
                            " (Rate-Limit ohne Token)"
                        } else {
                            ""
                        };
                        outcome.note = Some(format!("status {}{hint}", f.status));
                    }
                }
                None => outcome.note = Some("the answer is not JSON".to_string()),
            }
            outcome
        }
        Err(e) => Outcome::failed(e),
    }
}

// ---------------------------------------------------------------- Hacker News

async fn hacker_news(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let url = format!(
        "https://hn.algolia.com/api/v1/search?query={}&hitsPerPage={}",
        encode_query(&req.query),
        req.max_results()
    );
    match fetch::get(client, &url, CAP).await {
        Ok(f) => {
            let mut outcome = Outcome {
                bytes_raw: f.bytes_raw,
                ..Default::default()
            };
            match json(&f.body) {
                Some(v) => {
                    if let Some(hits) = v.get("hits").and_then(|h| h.as_array()) {
                        for hit in hits.iter().take(req.max_results()) {
                            let title = hit
                                .get("title")
                                .or_else(|| hit.get("story_title"))
                                .and_then(|t| t.as_str())
                                .unwrap_or("")
                                .to_string();
                            let url = hit
                                .get("url")
                                .and_then(|u| u.as_str())
                                .map(|u| u.to_string())
                                .unwrap_or_else(|| {
                                    format!(
                                        "https://news.ycombinator.com/item?id={}",
                                        hit.get("objectID")
                                            .and_then(|o| o.as_str())
                                            .unwrap_or("0")
                                    )
                                });
                            let text = hit
                                .get("story_text")
                                .or_else(|| hit.get("comment_text"))
                                .and_then(|t| t.as_str())
                                .map(clean)
                                .unwrap_or_default();
                            if title.is_empty() && text.is_empty() {
                                continue;
                            }
                            outcome.passages.push(Passage {
                                title,
                                url,
                                text,
                                published: hit
                                    .get("created_at")
                                    .and_then(|c| c.as_str())
                                    .map(|c| c.to_string()),
                            });
                        }
                    }
                    if outcome.passages.is_empty() {
                        outcome.note = Some(format!("status {}, no hits", f.status));
                    }
                }
                None => outcome.note = Some("the answer is not JSON".to_string()),
            }
            outcome
        }
        Err(e) => Outcome::failed(e),
    }
}

// ---------------------------------------------------------------- crates.io

async fn crates_io(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let url = format!(
        "https://crates.io/api/v1/crates?q={}&per_page={}",
        encode_query(&req.query),
        req.max_results()
    );
    match fetch::get(client, &url, CAP).await {
        Ok(f) => {
            let mut outcome = Outcome {
                bytes_raw: f.bytes_raw,
                ..Default::default()
            };
            match json(&f.body) {
                Some(v) => {
                    if let Some(items) = v.get("crates").and_then(|c| c.as_array()) {
                        for it in items.iter().take(req.max_results()) {
                            let name = it
                                .get("name")
                                .and_then(|n| n.as_str())
                                .unwrap_or("")
                                .to_string();
                            if name.is_empty() {
                                continue;
                            }
                            let mut text = it
                                .get("description")
                                .and_then(|d| d.as_str())
                                .unwrap_or("")
                                .to_string();
                            if let Some(v) = it.get("max_version").and_then(|m| m.as_str()) {
                                text.push_str(&format!(" (v{v})"));
                            }
                            outcome.passages.push(Passage {
                                title: name.clone(),
                                url: format!("https://crates.io/crates/{name}"),
                                text,
                                published: it
                                    .get("updated_at")
                                    .and_then(|u| u.as_str())
                                    .map(|u| u.to_string()),
                            });
                        }
                    }
                    if outcome.passages.is_empty() {
                        outcome.note = Some(format!("status {}, no crates", f.status));
                    }
                }
                None => outcome.note = Some("the answer is not JSON".to_string()),
            }
            outcome
        }
        Err(e) => Outcome::failed(e),
    }
}

// ---------------------------------------------------------------- PyPI

fn is_valid_pypi_token(token: &str) -> bool {
    !token.is_empty()
        && !token.starts_with('.')
        && !token.ends_with('.')
        && !token.contains("..")
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn pypi_tokens(req: &SearchRequest) -> Vec<String> {
    let mut tokens: Vec<String> = req
        .keywords
        .iter()
        .map(|k| k.trim().to_ascii_lowercase())
        .filter(|k| k.len() >= 3 && is_valid_pypi_token(k))
        .collect();
    if tokens.is_empty() {
        tokens = req
            .query
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_' && c != '.')
            .map(|w| w.to_ascii_lowercase())
            .filter(|w| w.len() >= 3 && is_valid_pypi_token(w))
            .collect();
    }
    tokens.dedup();
    tokens.truncate(3);
    tokens
}

pub fn pypi_urls(req: &SearchRequest) -> Vec<String> {
    pypi_tokens(req)
        .into_iter()
        .filter(|token| is_valid_pypi_token(token))
        .map(|token| format!("https://pypi.org/pypi/{token}/json"))
        .collect()
}

async fn pypi(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let mut outcome = Outcome::default();
    for token in pypi_tokens(req) {
        if !is_valid_pypi_token(&token) {
            continue;
        }
        let url = format!("https://pypi.org/pypi/{token}/json");
        match fetch::get(client, &url, CAP).await {
            Ok(f) => {
                outcome.bytes_raw += f.bytes_raw;
                let parsed = json(&f.body);
                let info = parsed.as_ref().and_then(|v| v.get("info"));
                if let Some(info) = info {
                    let name = info
                        .get("name")
                        .and_then(|n| n.as_str())
                        .unwrap_or(&token)
                        .to_string();
                    let mut text = info
                        .get("summary")
                        .and_then(|s| s.as_str())
                        .unwrap_or("")
                        .to_string();
                    if let Some(desc) = info.get("description").and_then(|d| d.as_str()) {
                        let desc = desc.chars().take(2_000).collect::<String>();
                        text.push('\n');
                        text.push_str(&desc);
                    }
                    outcome.passages.push(Passage {
                        title: name.clone(),
                        url: format!("https://pypi.org/project/{name}/"),
                        text: clean(&text),
                        published: info
                            .get("version")
                            .and_then(|v| v.as_str())
                            .map(|v| v.to_string()),
                    });
                }
            }
            Err(e) => {
                if outcome.note.is_none() {
                    outcome.note = Some(e);
                }
            }
        }
    }
    if outcome.passages.is_empty() && outcome.note.is_none() {
        outcome.note = Some("kein Paket zu den Stichworten gefunden".to_string());
    }
    outcome
}

// ---------------------------------------------------------------- MDN

async fn mdn(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let url = format!(
        "https://developer.mozilla.org/api/v1/search?q={}&locale=en-US",
        encode_query(&req.query)
    );
    match fetch::get(client, &url, CAP).await {
        Ok(f) => {
            let mut outcome = Outcome {
                bytes_raw: f.bytes_raw,
                ..Default::default()
            };
            match json(&f.body) {
                Some(v) => {
                    if let Some(docs) = v.get("documents").and_then(|d| d.as_array()) {
                        for doc in docs.iter().take(req.max_results()) {
                            let path = doc
                                .get("mdn_url")
                                .and_then(|u| u.as_str())
                                .unwrap_or("")
                                .to_string();
                            if path.is_empty() {
                                continue;
                            }
                            outcome.passages.push(Passage {
                                title: doc
                                    .get("title")
                                    .and_then(|t| t.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                url: format!("https://developer.mozilla.org{path}"),
                                text: doc
                                    .get("summary")
                                    .and_then(|s| s.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                published: None,
                            });
                        }
                    }
                    if outcome.passages.is_empty() {
                        outcome.note = Some(format!("status {}, no documents", f.status));
                    }
                }
                None => outcome.note = Some("the answer is not JSON".to_string()),
            }
            outcome
        }
        Err(e) => Outcome::failed(e),
    }
}

// ---------------------------------------------------------------- RFC-Editor

/// RFC numbers that appear as `rfc<digits>.txt` links on the search page.
pub fn rfc_numbers(body: &str) -> Vec<String> {
    let low = body.to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    let mut idx = 0usize;
    while let Some(p) = low[idx..].find("rfc") {
        let start = idx + p + 3;
        let digits: String = low[start..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if digits.len() >= 3 && digits.len() <= 5 {
            let after = &low[start + digits.len()..];
            if after.starts_with(".txt") || after.starts_with('/') || after.starts_with('"') {
                if !out.contains(&digits) {
                    out.push(digits);
                }
            }
        }
        idx = start;
    }
    out
}

async fn rfc(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let search = format!(
        "https://www.rfc-editor.org/search/rfc_search_detail.php?title={}&pubstatus%5B%5D=Any&pub_date_type=any",
        encode_query(&req.query)
    );
    let mut outcome = Outcome::default();
    let listing = match fetch::get(client, &search, CAP).await {
        Ok(f) => {
            outcome.bytes_raw += f.bytes_raw;
            f.body
        }
        Err(e) => return Outcome::failed(e),
    };
    let numbers = rfc_numbers(&listing);
    for num in numbers.into_iter().take(2) {
        let url = format!("https://www.rfc-editor.org/rfc/rfc{num}.txt");
        match fetch::get(client, &url, 400_000).await {
            Ok(f) => {
                outcome.bytes_raw += f.bytes_raw;
                let text = match f.body.find("Abstract") {
                    Some(p) => f.body[p..].chars().take(3_000).collect::<String>(),
                    None => f.body.chars().take(3_000).collect::<String>(),
                };
                let title = f
                    .body
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
                outcome.passages.push(Passage {
                    title: if title.is_empty() {
                        format!("RFC {num}")
                    } else {
                        format!("RFC {num} — {title}")
                    },
                    url,
                    text,
                    published: None,
                });
            }
            Err(e) => {
                if outcome.note.is_none() {
                    outcome.note = Some(e);
                }
            }
        }
    }
    if outcome.passages.is_empty() && outcome.note.is_none() {
        outcome.note = Some("no RFC number on the search page".to_string());
    }
    outcome
}

// ---------------------------------------------------------------- RSS / Atom

pub fn parse_rss(body: &str) -> Vec<Passage> {
    let mut out = Vec::new();
    let items = blocks(body, "<item>", "</item>");
    let entries = blocks(body, "<entry>", "</entry>");
    let chunks: Vec<&str> = if !items.is_empty() { items } else { entries };
    for chunk in chunks {
        let title = clean(tag_text(chunk, "title").unwrap_or(""));
        let link = tag_text(chunk, "link")
            .map(|l| l.trim().to_string())
            .or_else(|| attr(chunk, "href"))
            .unwrap_or_default();
        let text = clean(
            tag_text(chunk, "description")
                .or_else(|| tag_text(chunk, "summary"))
                .or_else(|| tag_text(chunk, "content"))
                .unwrap_or(""),
        );
        let published = tag_text(chunk, "pubDate")
            .or_else(|| tag_text(chunk, "updated"))
            .map(|p| p.trim().to_string());
        if link.is_empty() && text.is_empty() {
            continue;
        }
        out.push(Passage {
            title,
            url: link,
            text,
            published,
        });
    }
    out
}

async fn rss(_: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let client = &fetch::client_for_foreign_urls(req.timeout());
    let mut outcome = Outcome::default();
    if req.urls.is_empty() {
        return Outcome::failed("rss needs the field urls".to_string());
    }
    for url in req.urls.iter().take(6) {
        if let Err(e) = fetch::check_url(url) {
            if outcome.note.is_none() {
                outcome.note = Some(e);
            }
            continue;
        }
        match fetch::get(client, url, CAP).await {
            Ok(f) => {
                outcome.bytes_raw += f.bytes_raw;
                let mut passages = parse_rss(&f.body);
                passages.truncate(req.max_results());
                outcome.passages.extend(passages);
            }
            Err(e) => {
                if outcome.note.is_none() {
                    outcome.note = Some(e);
                }
            }
        }
    }
    if outcome.passages.is_empty() && outcome.note.is_none() {
        outcome.note = Some("no items in the feeds".to_string());
    }
    outcome
}

// ---------------------------------------------------------------- DuckDuckGo (fallback only)

pub fn parse_duckduckgo(body: &str, limit: usize) -> Vec<Passage> {
    let mut out: Vec<Passage> = Vec::new();
    let mut idx = 0usize;
    while out.len() < limit {
        let p = match body[idx..].find("result__a") {
            Some(p) => idx + p,
            None => break,
        };
        let seg_start = body[..p].rfind("<a").unwrap_or(p);
        let seg = &body[seg_start..];
        let href = attr(seg, "href").unwrap_or_default();
        let text_start = seg.find('>').map(|x| x + 1).unwrap_or(0);
        let text_end = seg[text_start..]
            .find("</a>")
            .map(|x| x + text_start)
            .unwrap_or(seg.len());
        let title = clean(&seg[text_start..text_end]);
        let url = normalize_ddg_url(&href);
        if !url.is_empty() && !title.trim().is_empty() {
            out.push(Passage {
                title: title.trim().to_string(),
                url,
                text: String::new(),
                published: None,
            });
        }
        idx = p + "result__a".len();
    }
    out
}

fn normalize_ddg_url(href: &str) -> String {
    let decoded = pct_decode(href);
    if let Some(p) = decoded.find("uddg=") {
        let rest = &decoded[p + "uddg=".len()..];
        let end = rest.find('&').unwrap_or(rest.len());
        return pct_decode(&rest[..end]);
    }
    if decoded.starts_with("//") {
        return format!("https:{decoded}");
    }
    decoded
}

async fn duckduckgo(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let url = format!(
        "https://html.duckduckgo.com/html/?q={}",
        encode_query(&req.query)
    );
    match fetch::get(client, &url, CAP).await {
        Ok(f) => {
            let passages = parse_duckduckgo(&f.body, req.max_results());
            let mut outcome = Outcome {
                passages,
                bytes_raw: f.bytes_raw,
                note: None,
            };
            if outcome.passages.is_empty() {
                outcome.note = Some(format!("status {}, no result__a", f.status));
            }
            outcome
        }
        Err(e) => Outcome::failed(e),
    }
}

// -------------------------------------------------------------- SearxNG

/// Base URL of the SearxNG instance from `SEARXNG_URL`, without trailing slash.
/// The instance must allow the JSON format (`search.formats: [html, json]`).
pub fn searxng_base() -> Option<String> {
    searxng_base_from(std::env::var("SEARXNG_URL").ok())
}

/// Pure part of `searxng_base`, so the parsing rule stays testable.
pub fn searxng_base_from(raw: Option<String>) -> Option<String> {
    let base = raw?.trim().trim_end_matches('/').to_string();
    if base.is_empty() {
        None
    } else {
        Some(base)
    }
}

pub fn parse_searxng(body: &str, limit: usize) -> Vec<Passage> {
    let mut out: Vec<Passage> = Vec::new();
    let value = match json(body) {
        Some(v) => v,
        None => return out,
    };
    let empty = Vec::new();
    let results = value
        .get("results")
        .and_then(|r| r.as_array())
        .unwrap_or(&empty);
    for item in results.iter() {
        if out.len() >= limit {
            break;
        }
        let title = clean(item.get("title").and_then(|x| x.as_str()).unwrap_or(""));
        let url = item
            .get("url")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let text = clean(item.get("content").and_then(|x| x.as_str()).unwrap_or(""));
        if url.is_empty() || title.trim().is_empty() {
            continue;
        }
        out.push(Passage {
            title: title.trim().to_string(),
            url,
            text,
            published: item
                .get("publishedDate")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string()),
        });
    }
    out
}

pub fn searxng_url(base: &str, req: &SearchRequest) -> String {
    format!(
        "{}/search?q={}&format=json&language={}",
        base,
        encode_query(&req.query),
        encode_query(&req.lang_or("en"))
    )
}

async fn searxng(client: &reqwest::Client, req: &SearchRequest) -> Outcome {
    let base = match searxng_base() {
        Some(b) => b,
        None => return Outcome::failed("SEARXNG_URL nicht gesetzt"),
    };
    let url = searxng_url(&base, req);
    match fetch::get(client, &url, CAP).await {
        Ok(f) => {
            let passages = parse_searxng(&f.body, req.max_results());
            let mut outcome = Outcome {
                passages,
                bytes_raw: f.bytes_raw,
                note: None,
            };
            if outcome.passages.is_empty() {
                outcome.note = Some(format!(
                    "status {}, no JSON hits (is format=json enabled in SearxNG?)",
                    f.status
                ));
            }
            outcome
        }
        Err(e) => Outcome::failed(format!("{e} ({base})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn papers_of_europe_pmc_and_crossref_are_read() {
        let e = parse_europe_pmc(&serde_json::json!({"resultList": {"result": [{"id": "1", "source": "MED", "doi": "10.1/x", "title": "A <i>b</i>", "abstractText": "<p>Text</p>", "firstPublicationDate": "2026-01-02"}, {"id": "2", "source": "PPR"}, {}]}}));
        assert_eq!((e.len(), e[0].url.as_str(), e[0].text.as_str(), e[1].url.as_str()), (2, "https://doi.org/10.1/x", "Text", "https://europepmc.org/article/PPR/2"));
        let c = parse_crossref(&serde_json::json!({"message": {"items": [{"DOI": "10.2/y", "title": ["T"], "issued": {"date-parts": [[2025, 3]]}, "container-title": ["J"]}, {"title": ["no doi"]}]}}));
        assert_eq!((c.len(), c[0].published.as_deref(), c[0].text.as_str()), (1, Some("2025-03"), "J"));
    }

    const ATOM: &str = r#"<?xml version="1.0"?>
        <feed><entry>
            <id>http://arxiv.org/abs/2401.00001v1</id>
            <title>Zero KYC
              Search Engine</title>
            <summary>Wir bauen eine
              Suchmaschine ohne Login.</summary>
            <published>2024-01-01T00:00:00Z</published>
        </entry><entry>
            <id>http://arxiv.org/abs/2401.00002v1</id>
            <title>Zweiter Treffer</title>
            <summary>Abstract zwei.</summary>
        </entry></feed>"#;

    const SEARX_JSON: &str = r#"{"results":[
        {"title":"SearxNG &amp; Rust","url":"https://example.org/a","content":"Ein <b>Treffer</b> mit Text."},
        {"title":"  ","url":"https://example.org/b","content":"ohne Titel"},
        {"title":"ohne URL","url":"","content":"x"}
    ]}"#;

    #[test]
    fn searxng_json_results_are_parsed() {
        let got = parse_searxng(SEARX_JSON, 5);
        assert_eq!(got.len(), 1, "empty title and empty url are dropped");
        assert_eq!(got[0].url, "https://example.org/a");
        assert_eq!(got[0].title, "SearxNG & Rust");
        assert!(got[0].text.contains("Treffer"));
        assert!(!got[0].text.contains('<'), "tags survive: {}", got[0].text);
        assert!(parse_searxng("kein json", 5).is_empty());
        assert_eq!(parse_searxng(SEARX_JSON, 0).len(), 0);
    }

    #[test]
    fn a_missing_searxng_url_is_not_a_silent_pass() {
        assert_eq!(searxng_base_from(None), None);
        assert_eq!(searxng_base_from(Some("   ".to_string())), None);
        assert_eq!(
            searxng_base_from(Some("http://127.0.0.1:8080/".to_string())).as_deref(),
            Some("http://127.0.0.1:8080")
        );
    }

    #[test]
    fn parses_arxiv_entries() {
        let p = parse_arxiv(ATOM);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].url, "http://arxiv.org/abs/2401.00001v1");
        assert_eq!(p[0].title, "Zero KYC Search Engine");
        assert!(p[0].text.contains("ohne Login"));
        assert_eq!(p[0].published.as_deref(), Some("2024-01-01T00:00:00Z"));
    }

    #[test]
    fn parses_rss_and_atom() {
        let rss = r#"<rss><channel><item><title>Meldung</title><link>https://example.org/a</link>
            <description>Text der Meldung</description><pubDate>Mo, 01 Jan 2024</pubDate></item></channel></rss>"#;
        let p = parse_rss(rss);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].title, "Meldung");
        assert_eq!(p[0].text, "Text der Meldung");

        let atom = r#"<feed><entry><title>Atompost</title><link href="https://example.org/b"/>
            <summary>Kurzfassung</summary></entry></feed>"#;
        let p = parse_rss(atom);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].url, "https://example.org/b");
        assert_eq!(p[0].text, "Kurzfassung");
    }

    #[test]
    fn ddg_links_are_unwrapped() {
        let body = r#"<a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2Fx&amp;rut=1">Titel X</a>"#;
        let p = parse_duckduckgo(body, 5);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].title, "Titel X");
        assert_eq!(p[0].url, "https://example.org/x");
    }

    #[test]
    fn rfc_numbers_are_extracted() {
        let body = r#"<a href="/rfc/rfc9110.txt">RFC 9110</a> <a href="/rfc/rfc2616.txt">x</a> rfc12"#;
        let n = rfc_numbers(body);
        assert_eq!(n, vec!["9110".to_string(), "2616".to_string()]);
    }

    #[test]
    fn inverted_index_is_rebuilt_in_order() {
        let idx: Value = serde_json::from_str(r#"{"b":[1],"a":[0],"c":[2]}"#).unwrap();
        assert_eq!(inverted_index(&idx), "a b c");
    }

    #[test]
    fn pypi_tokens_prefer_keywords() {
        let req: SearchRequest =
            serde_json::from_str(r#"{"query":"a b c","keywords":["requests","httpx"]}"#).unwrap();
        assert_eq!(pypi_tokens(&req), vec!["requests", "httpx"]);
    }

    #[tokio::test]
    async fn rss_blocks_private_and_metadata_urls_without_connecting() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let local_url = format!("http://{addr}/feed.xml");
        let accept_task = tokio::spawn(async move {
            tokio::time::timeout(std::time::Duration::from_millis(250), listener.accept()).await
        });

        let req: SearchRequest = serde_json::from_value(serde_json::json!({
            "query": "test",
            "sources": ["rss"],
            "urls": [
                local_url,
                "http://169.254.169.254/latest/meta-data/",
                "http://[::1]/feed.xml",
                "http://192.168.1.1/feed.xml",
                "file:///etc/passwd"
            ]
        }))
        .unwrap();

        let client = fetch::client(std::time::Duration::from_secs(2));
        let outcome = dispatch(SourceKind::Rss, &client, &req).await;
        assert!(outcome.passages.is_empty());
        assert!(
            outcome
                .note
                .as_deref()
                .unwrap_or("")
                .contains("local network"),
            "unexpected note: {:?}",
            outcome.note
        );
        // Local listener must never receive a connection.
        assert!(
            accept_task.await.unwrap().is_err(),
            "SSRF guard allowed a connection to 127.0.0.1"
        );
    }

    #[test]
    fn wikipedia_url_rejects_host_injection_in_lang() {
        let req: SearchRequest = serde_json::from_value(serde_json::json!({
            "query": "rust",
            "lang": "en.attacker.invalid#"
        }))
        .unwrap();
        let (lang, url) = wikipedia_url(&req);
        assert_eq!(lang, "en");
        assert!(url.starts_with("https://en.wikipedia.org/w/api.php?"));
        assert!(!url.contains("attacker.invalid"));
    }

    #[test]
    fn pypi_tokens_reject_path_and_query_injection() {
        let req: SearchRequest = serde_json::from_value(serde_json::json!({
            "query": "ok",
            "keywords": [
                "../../simple",
                "requests?foo=bar",
                "pkg#frag",
                "pkg/sub",
                "zope.interface",
                "my_pkg-1"
            ]
        }))
        .unwrap();
        let urls = pypi_urls(&req);
        assert_eq!(
            urls,
            vec![
                "https://pypi.org/pypi/zope.interface/json",
                "https://pypi.org/pypi/my_pkg-1/json",
            ]
        );
    }

    #[test]
    fn searxng_url_validates_and_encodes_language() {
        let req: SearchRequest = serde_json::from_value(serde_json::json!({
            "query": "rust mcp",
            "lang": "en&engines=evil"
        }))
        .unwrap();
        let url = searxng_url("http://127.0.0.1:8088", &req);
        assert_eq!(
            url,
            "http://127.0.0.1:8088/search?q=rust%20mcp&format=json&language=en"
        );

        let valid: SearchRequest = serde_json::from_value(serde_json::json!({
            "query": "rust",
            "lang": "de-de"
        }))
        .unwrap();
        assert_eq!(
            searxng_url("http://127.0.0.1:8088", &valid),
            "http://127.0.0.1:8088/search?q=rust&format=json&language=de-de"
        );
    }

    #[test]
    fn pct_decode_handles_multibyte_utf8_after_percent_without_panicking() {
        assert_eq!(pct_decode("%ä"), "%ä");
        assert_eq!(pct_decode("%€"), "%€");
        assert_eq!(pct_decode("%aä"), "%aä");
        assert_eq!(pct_decode("%中"), "%中");
        assert_eq!(pct_decode("%20%ä%2F"), " %ä/");
        assert_eq!(pct_decode("%"), "%");
        assert_eq!(pct_decode("%a"), "%a");
    }
}
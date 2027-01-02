//! Request and response types of the `search` tool.

use serde::{Deserialize, Serialize};
use std::time::Duration;

fn default_lang() -> String {
    "en".to_string()
}
fn default_ctx() -> usize {
    1
}
fn default_per_source() -> usize {
    5
}
fn default_max_bytes() -> usize {
    24_000
}
fn default_timeout() -> u64 {
    8_000
}
fn default_true() -> bool {
    true
}

/// One structured search job: the model sends one of these instead of N single HTTP requests.
#[derive(Debug, Clone, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub sources: Vec<String>,
    /// `science` or `code`: a set of sources, used when `sources` is empty.
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default = "default_lang")]
    pub lang: String,
    #[serde(default = "default_ctx")]
    pub context_paragraphs: usize,
    #[serde(default = "default_per_source")]
    pub max_results_per_source: usize,
    #[serde(default = "default_max_bytes")]
    pub max_bytes: usize,
    #[serde(default = "default_true")]
    pub dedup: bool,
    #[serde(default)]
    pub web_fallback: bool,
    #[serde(default = "default_true")]
    pub sanitize: bool,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
}

impl SearchRequest {
    /// Lower-cased search needles: explicit keywords plus query words of 3+ chars.
    pub fn needles(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for k in &self.keywords {
            let k = k.trim().to_lowercase();
            if !k.is_empty() {
                v.push(k);
            }
        }
        for w in self.query.split(|c: char| !c.is_alphanumeric()) {
            let w = w.to_lowercase();
            if w.chars().count() >= 3 {
                v.push(w);
            }
        }
        v.sort();
        v.dedup();
        v
    }

    pub fn max_results(&self) -> usize {
        self.max_results_per_source.clamp(1, 20)
    }

    pub fn budget(&self) -> usize {
        self.max_bytes.clamp(1_000, 200_000)
    }

    pub fn context(&self) -> usize {
        self.context_paragraphs.min(6)
    }

    pub fn lang_or(&self, fallback: &str) -> String {
        let l = self.lang.trim();
        if is_valid_lang(l) {
            l.to_string()
        } else if is_valid_lang(fallback) {
            fallback.to_string()
        } else {
            "en".to_string()
        }
    }

    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.clamp(500, 60_000))
    }
}

/// One ranked search hit.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub source: String,
    pub snippet: String,
    pub score: f64,
    /// True as soon as the injection filter removed anything from this passage.
    pub untrusted: bool,
    pub published: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct SourceReport {
    pub name: String,
    pub ok: bool,
    pub hits: usize,
    pub bytes_raw: usize,
    pub note: Option<String>,
}

/// Result of one search job, before and after compression.
#[derive(Debug, Clone, Serialize, Default)]
pub struct SearchResult {
    pub query: String,
    pub hits: Vec<Hit>,
    pub reports: Vec<SourceReport>,
    pub bytes_raw: usize,
    pub bytes_out: usize,
    pub dedup_dropped: usize,
    pub lines_removed: usize,
    pub latency_ms: u64,
    pub fallback_used: bool,
}

impl SearchResult {
    /// Compressed bytes as percentage of the raw bytes that were fetched.
    pub fn ratio_percent(&self) -> f64 {
        if self.bytes_raw == 0 {
            0.0
        } else {
            self.bytes_out as f64 * 100.0 / self.bytes_raw as f64
        }
    }

    pub fn summary_line(&self) -> String {
        self.summary_line_with(self.bytes_out)
    }

    /// Summary line for a known output size, so a renderer can report the real ratio.
    pub fn summary_line_with(&self, bytes_out: usize) -> String {
        let srcs: Vec<String> = self
            .reports
            .iter()
            .map(|r| format!("{}={}{}", r.name, r.hits, if r.ok { "" } else { "!" }))
            .collect();
        let ratio = if self.bytes_raw == 0 {
            0.0
        } else {
            bytes_out as f64 * 100.0 / self.bytes_raw as f64
        };
        format!(
            "sources: {} | bytes_raw={} bytes_out={} ({ratio:.1} %) | dedup_dropped={} | lines_removed={} | latency_ms={}",
            srcs.join(" "),
            self.bytes_raw,
            bytes_out,
            self.dedup_dropped,
            self.lines_removed,
            self.latency_ms
        )
    }
}

/// Validate language codes strictly against ASCII `^[a-z]{2,12}(-[a-z]{2,12})?$`.
pub fn is_valid_lang(s: &str) -> bool {
    let mut parts = s.split('-');
    let Some(first) = parts.next() else {
        return false;
    };
    let valid_seg =
        |seg: &str| (2..=12).contains(&seg.len()) && seg.bytes().all(|b| b.is_ascii_lowercase());
    if !valid_seg(first) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(second) => valid_seg(second) && parts.next().is_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needles_lowercase_and_short_words_dropped() {
        let req: SearchRequest = serde_json::from_str(
            r#"{"query":"Zero Cost Search in Rust","keywords":["Filter"]}"#,
        )
        .unwrap();
        let n = req.needles();
        assert!(n.contains(&"filter".to_string()));
        assert!(n.contains(&"zero".to_string()));
        assert!(n.contains(&"rust".to_string()));
        assert!(n.contains(&"cost".to_string()));
        assert!(!n.contains(&"in".to_string()));
    }

    #[test]
    fn defaults_are_sane() {
        let req: SearchRequest = serde_json::from_str(r#"{"query":"x"}"#).unwrap();
        assert_eq!(req.max_results(), 5);
        assert_eq!(req.budget(), 24_000);
        assert!(req.sanitize && req.dedup);
        assert!(!req.web_fallback);
        assert_eq!(req.timeout().as_millis(), 8_000);
    }

    #[test]
    fn budget_and_timeout_are_clamped() {
        let req: SearchRequest =
            serde_json::from_str(r#"{"query":"x","max_bytes":5,"timeout_ms":1}"#).unwrap();
        assert_eq!(req.budget(), 1_000);
        assert_eq!(req.timeout().as_millis(), 500);
    }

    #[test]
    fn ratio_is_zero_without_raw_bytes() {
        let r = SearchResult::default();
        assert_eq!(r.ratio_percent(), 0.0);
        assert!(r.summary_line().contains("bytes_raw=0"));
    }

    #[test]
    fn lang_validation_accepts_ascii_codes_and_rejects_injection() {
        for good in ["en", "de", "simple", "pt-br", "zh-classical"] {
            let req: SearchRequest =
                serde_json::from_str(&format!(r#"{{"query":"x","lang":"{good}"}}"#)).unwrap();
            assert_eq!(req.lang_or("en"), good);
        }
        for bad in [
            "",
            "a",
            "abcdefghijklm",
            "en-us-extra",
            "en.evil.com#",
            "127.0.0.1#",
            "en/../../x",
            "en?a=1",
            "EN",
            "de_DE",
            "-en",
            "en-",
            "de@127.0.0.1",
        ] {
            let req: SearchRequest = serde_json::from_value(serde_json::json!({
                "query": "x",
                "lang": bad,
            }))
            .unwrap();
            assert_eq!(req.lang_or("en"), "en", "bad lang accepted: {bad}");
        }
    }
}
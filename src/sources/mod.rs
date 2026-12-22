//! login-free source registry and the per-source result types.

pub mod connectors;

use crate::model::SearchRequest;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    Arxiv,
    OpenAlex,
    Semantic,
    /// Life sciences: PubMed, PMC and preprints.
    EuropePmc,
    /// The DOI registry: journals, books, conference papers.
    Crossref,
    Wikipedia,
    Github,
    HackerNews,
    Crates,
    Pypi,
    Mdn,
    Rfc,
    Rss,
    DuckDuckGo,
    /// A local or remote SearxNG, only queried when `SEARXNG_URL` is set.
    Searxng,
}

impl SourceKind {
    /// Sources that are queried when the request names none.
    pub const DEFAULT: [SourceKind; 9] = [
        SourceKind::Arxiv,
        SourceKind::OpenAlex,
        SourceKind::Semantic,
        SourceKind::Wikipedia,
        SourceKind::Github,
        SourceKind::HackerNews,
        SourceKind::Crates,
        SourceKind::Mdn,
        SourceKind::Rfc,
    ];

    /// The sources of a topic. `science` asks only papers, `code` only packages, repositories and standards.
    pub fn of_topic(topic: &str) -> Option<&'static [SourceKind]> {
        use SourceKind::*;
        match topic.trim().to_ascii_lowercase().as_str() {
            "science" => Some(&[Arxiv, OpenAlex, Semantic, EuropePmc, Crossref, Wikipedia]),
            "code" => Some(&[Github, Crates, Pypi, Mdn, Rfc, HackerNews]),
            _ => None,
        }
    }

    /// Every name the tool schema accepts.
    pub const NAMES: [&'static str; 15] = [
        "arxiv",
        "openalex",
        "semantic",
        "europepmc",
        "crossref",
        "wikipedia",
        "github",
        "hn",
        "crates",
        "pypi",
        "mdn",
        "rfc",
        "rss",
        "duckduckgo",
        "searxng",
    ];

    pub fn name(self) -> &'static str {
        match self {
            SourceKind::Arxiv => "arxiv",
            SourceKind::OpenAlex => "openalex",
            SourceKind::Semantic => "semantic",
            SourceKind::EuropePmc => "europepmc",
            SourceKind::Crossref => "crossref",
            SourceKind::Wikipedia => "wikipedia",
            SourceKind::Github => "github",
            SourceKind::HackerNews => "hn",
            SourceKind::Crates => "crates",
            SourceKind::Pypi => "pypi",
            SourceKind::Mdn => "mdn",
            SourceKind::Rfc => "rfc",
            SourceKind::Rss => "rss",
            SourceKind::DuckDuckGo => "duckduckgo",
            SourceKind::Searxng => "searxng",
        }
    }

    pub fn parse(name: &str) -> Option<SourceKind> {
        match name.trim().to_ascii_lowercase().as_str() {
            "arxiv" => Some(SourceKind::Arxiv),
            "openalex" | "open_alex" | "open-alex" => Some(SourceKind::OpenAlex),
            "semantic" | "semanticscholar" | "semantic_scholar" => Some(SourceKind::Semantic),
            "europepmc" | "pubmed" | "pmc" => Some(SourceKind::EuropePmc),
            "crossref" | "doi" => Some(SourceKind::Crossref),
            "wikipedia" | "wiki" => Some(SourceKind::Wikipedia),
            "github" | "gh" => Some(SourceKind::Github),
            "hn" | "hackernews" | "hacker_news" => Some(SourceKind::HackerNews),
            "crates" | "crates.io" | "cratesio" => Some(SourceKind::Crates),
            "pypi" => Some(SourceKind::Pypi),
            "mdn" => Some(SourceKind::Mdn),
            "rfc" | "rfc-editor" | "ietf" => Some(SourceKind::Rfc),
            "rss" | "atom" | "feed" | "feeds" => Some(SourceKind::Rss),
            "duckduckgo" | "ddg" => Some(SourceKind::DuckDuckGo),
            "searxng" | "searx" => Some(SourceKind::Searxng),
            _ => None,
        }
    }

    /// RSS needs URLs from the request, every other source builds its own URL.
    pub fn needs_urls(self) -> bool {
        matches!(self, SourceKind::Rss)
    }
}

/// One raw document a source produced, before sanitizing and windowing.
#[derive(Debug, Clone, Default)]
pub struct Passage {
    pub title: String,
    pub url: String,
    pub text: String,
    pub published: Option<String>,
}

/// What one source returned, including how many bytes it cost.
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub passages: Vec<Passage>,
    pub bytes_raw: usize,
    pub note: Option<String>,
}

impl Outcome {
    pub fn failed(note: impl Into<String>) -> Self {
        Outcome {
            note: Some(note.into()),
            ..Default::default()
        }
    }

    pub fn with_bytes(mut self, bytes: usize) -> Self {
        self.bytes_raw += bytes;
        self
    }
}

/// Run one source connector. Never fails hard: errors land in `note`.
pub async fn fetch_source(
    kind: SourceKind,
    client: &reqwest::Client,
    req: &SearchRequest,
) -> Outcome {
    connectors::dispatch(kind, client, req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for name in SourceKind::NAMES {
            let kind = SourceKind::parse(name).expect(name);
            assert_eq!(kind.name(), name);
        }
    }

    #[test]
    fn aliases_are_accepted() {
        assert_eq!(SourceKind::parse("Crates.io"), Some(SourceKind::Crates));
        assert_eq!(SourceKind::parse("wiki"), Some(SourceKind::Wikipedia));
        assert_eq!(SourceKind::parse("ddg"), Some(SourceKind::DuckDuckGo));
        assert_eq!(SourceKind::parse("searx"), Some(SourceKind::Searxng));
        assert_eq!(SourceKind::parse("nope"), None);
    }

    #[test]
    fn searxng_is_opt_in_and_never_a_default_source() {
        assert!(!SourceKind::DEFAULT.contains(&SourceKind::Searxng));
        assert!(!SourceKind::Searxng.needs_urls());
    }

    #[test]
    fn only_rss_needs_urls() {
        assert!(SourceKind::Rss.needs_urls());
        assert!(!SourceKind::Arxiv.needs_urls());
    }
}
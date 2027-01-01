# `laertes-search` Source & Budget Reference

## Topics and Source IDs

| Topic | Source ID | Accepted Aliases | Notes |
|---|---|---|---|
| `science` | `arxiv` | — | Raise `timeout_ms` to `20000` for heavy queries |
| `science` | `openalex` | `open_alex`, `open-alex` | Fast, structured scholarly abstracts |
| `science` | `semantic` | `semanticscholar` | May return HTTP 429 without key |
| `science` | `europepmc` | `pubmed`, `pmc` | Biomedical & life sciences |
| `science` | `crossref` | `doi` | DOI metadata |
| `science` | `wikipedia` | `wiki` | Supports `lang` (default `"en"`) |
| `code` | `github` | `gh` | Public repositories & READMEs |
| `code` | `crates` | `crates.io`, `cratesio` | Rust crate registry |
| `code` | `pypi` | — | Put exact package names in `keywords` |
| `code` | `mdn` | — | MDN Web Docs |
| `code` | `rfc` | `rfc-editor`, `ietf` | IETF RFC documents |
| `code` | `hn` | `hackernews` | Hacker News threads |
| custom | `rss` | `atom`, `feed`, `feeds` | Requires `urls` array |
| web | `searxng` | `searx` | Opt-in via `SEARXNG_URL` env var |
| web | `duckduckgo` | `ddg` | Used when `web_fallback: true` and all sources are empty |

## Recommended Byte Budgets

- `search` default: `24000` bytes (range `1000..200000`)
- `fetch_url` default: `12000` bytes (range `500..200000`)
- Private/loopback IP access is blocked by default; set `SEARCH_ALLOW_PRIVATE=1` only when intentionally fetching local network documentation.

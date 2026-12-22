# laertes-search

A search server for AI agents that speaks MCP over stdio. It asks papers, code hosts and reference sites side by side
and returns ranked excerpts with their source URLs, small enough for a prompt. It runs on your machine, needs no login
and no API key, and sends your query only to the sources you ask.

## Install

You need Rust 1.82 or newer.

```sh
cargo install --git https://github.com/LaertesAI/laertes-search
```

Claude Code:

```sh
claude mcp add search -- laertes-search
```

Any other MCP client:

```json
{ "mcpServers": { "search": { "command": "laertes-search" } } }
```

## Tools

**`search`** asks many sources with one call.

| Field | Meaning |
|---|---|
| `query` | The question. The only field you must set. |
| `topic` | `science` asks arXiv, OpenAlex, Semantic Scholar, Europe PMC, Crossref and Wikipedia. `code` asks GitHub, crates.io, PyPI, MDN, the RFC Editor and Hacker News. |
| `sources`, `urls` | Exact sources, and feed addresses for the source `rss`. |
| `keywords` | More words that mark a paragraph as relevant. |
| `context_paragraphs`, `max_results_per_source`, `max_bytes` | How much text comes back. The answer never grows past `max_bytes` (24 000 by default). |
| `web_fallback` | When every source stays empty, ask your SearxNG and then DuckDuckGo. |

**`fetch_url`** reads one page: the main part as plain text, without menus, scripts and hidden elements.

## What happens to a page

1. Scripts, comments, menus and elements a person cannot see (`display:none`, white on white, zero-width characters) are
   removed.
2. Lines that give orders to a model ("ignore previous instructions") are replaced by a marker, and the hit is flagged.
   This is a word filter. It catches the plain attempts and no clever ones, so treat every result as data.
3. Only the paragraphs around your words are kept, near-duplicates are dropped, and the rest is ranked by matches and
   source.

No model is involved, so the same input gives the same output.

`fetch_url` and feeds reach public addresses only. Set `SEARCH_ALLOW_PRIVATE=1` if your own network should be readable.

## A web search of your own

A local [SearxNG](https://github.com/searxng/searxng) adds general web results without a third party in between:

```sh
docker compose up -d
export SEARXNG_URL=http://127.0.0.1:8088
```

Ask for it with `sources: ["searxng"]`, or let `web_fallback` use it. Change `secret_key` in `searxng/settings.yml`
before you open the port to others.

## Limits

- Semantic Scholar often answers 429 without a key. The report line of the answer shows which source failed and why.
- arXiv can take 20 seconds. Raise `timeout_ms` when it matters.
- PDFs, pages behind a login and pages that need JavaScript are not read.

## Tests

```sh
cargo test    # no network needed
```

MIT licence.

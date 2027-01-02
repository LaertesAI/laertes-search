<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/header-dark.svg">
    <img src="assets/header-light.svg" alt="laertes-search — Local Rust MCP search server" width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/LaertesAI/laertes-search/actions/workflows/ci.yml"><img src="https://github.com/LaertesAI/laertes-search/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-192647.svg" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/rust-1.82%2B-C4623E.svg?logo=rust&logoColor=white" alt="Rust 1.82+">
  <img src="https://img.shields.io/badge/MCP-stdio-192647.svg" alt="MCP over stdio">
  <a href="https://discord.gg/Z8H6BMJxjT"><img src="https://img.shields.io/badge/Discord-Laertes%20AI-5865F2.svg?logo=discord&logoColor=white" alt="Discord"></a>
  <a href="https://huggingface.co/LaertesAI"><img src="https://img.shields.io/badge/Hugging%20Face-LaertesAI-FFD21E.svg?logo=huggingface&logoColor=black" alt="Hugging Face"></a>
  <a href="https://www.tensorblock.co/mcp/servers/github-laertesai-laertes-search-bd64c062"><img src="https://mcp-index.tensorblock.co/v1/servers/github-laertesai-laertes-search-bd64c062/badge.svg" alt="Indexed on TensorBlock MCP Index" /></a>
</p>

---

**`laertes-search`** is a fast, local [Model Context Protocol (MCP)](https://modelcontextprotocol.io) server written in Rust. It queries scientific paper indices, code registries, and technical reference sites in parallel and returns **ranked, deduplicated, byte-budgeted Markdown excerpts** with source URLs — sized for an LLM prompt.

- **Zero API keys, zero logins:** Runs directly on your machine over `stdio` and talks only to the sources you ask for.
- **Built for agent context budgets:** Strips scripts, menus, and invisible markup, drops near-duplicates, and caps answers to a hard byte budget (`24 KB` default for `search`, `12 KB` for `fetch_url`).
- **Deterministic & local:** No hidden LLM calls inside the search pipeline — the same input produces the same cleaned output.
- **Defense-in-depth defaults:** Flags and replaces plain prompt-injection lines and blocks private/loopback network addresses by default.

---

## Quick Start

### 1. Install

Build and install from source (requires Rust 1.82+):

```sh
cargo install --git https://github.com/LaertesAI/laertes-search
```

Or clone and build a release binary locally:

```sh
git clone https://github.com/LaertesAI/laertes-search
cd laertes-search
cargo build --release
```

> **Agent Skill included:** Ready-to-use `SKILL.md` for Claude Code, Codex, Cursor, and other `agentskills.io`-compatible agents is included in [`skills/laertes-research/`](skills/laertes-research/SKILL.md).

### 2. Connect your MCP client

<details open>
<summary><b>Claude Code</b></summary>

```sh
claude mcp add search -- laertes-search
```

</details>

<details>
<summary><b>Cursor</b> (<code>.cursor/mcp.json</code> or global MCP config)</summary>

```json
{
  "mcpServers": {
    "search": {
      "command": "laertes-search"
    }
  }
}
```

</details>

<details>
<summary><b>OpenCode</b> (<code>opencode.json</code>)</summary>

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "search": {
      "type": "local",
      "command": ["laertes-search"],
      "enabled": true
    }
  }
}
```

</details>

<details>
<summary><b>Claude Desktop / Generic stdio MCP Client</b></summary>

```json
{
  "mcpServers": {
    "search": {
      "command": "laertes-search"
    }
  }
}
```

</details>

---

## Supported Sources (15)

| Topic | Source ID | Aliases | Covers | In Default Set |
|---|---|---|---|:---:|
| `science` | `arxiv` | — | Preprints (CS, Math, Physics, Q-Bio, …) | Yes |
| `science` | `openalex` | `open_alex`, `open-alex` | Open scholarly graph & abstracts | Yes |
| `science` | `semantic` | `semanticscholar` | Semantic Scholar paper metadata | Yes |
| `science` | `europepmc` | `pubmed`, `pmc` | Life sciences, PubMed, PMC & preprints | — |
| `science` | `crossref` | `doi` | DOI registry (journals, books, proceedings) | — |
| `science` | `wikipedia` | `wiki` | Encyclopedia articles (`lang`, default `en`) | Yes |
| `code` | `github` | `gh` | Repositories & READMEs | Yes |
| `code` | `crates` | `crates.io`, `cratesio` | Rust crate registry | Yes |
| `code` | `pypi` | — | Python packages (`keywords` for package names) | — |
| `code` | `mdn` | — | MDN Web Docs | Yes |
| `code` | `rfc` | `rfc-editor`, `ietf` | IETF RFC standards | Yes |
| `code` | `hn` | `hackernews` | Hacker News discussions | Yes |
| `custom` | `rss` | `atom`, `feed`, `feeds` | Arbitrary RSS / Atom feed URLs (`urls`) | — |
| `web` | `searxng` | `searx` | Self-hosted SearxNG (opt-in via `SEARXNG_URL`) | — |
| `web` | `duckduckgo` | `ddg` | Web fallback when `web_fallback: true` | — |

---

## How It Works

```mermaid
flowchart LR
    A["MCP Client<br/>(stdio JSON-RPC)"] --> B["Parallel Connectors<br/>(topic or explicit sources)"]
    B --> C["HTML Cleanup<br/>(strip scripts, nav, hidden DOM)"]
    C --> D["Prompt-Injection Filter<br/>(heuristic flag & replace)"]
    D --> E["Windowing, Near-Dedup<br/>& Relevance Ranking"]
    E --> F["Byte-Budgeted Markdown<br/>(excerpts + source URLs)"]
```

1. **HTML Cleanup:** Scripts, comments, navigation menus, and elements hidden from humans (`display:none`, white-on-white, zero-width characters) are stripped.
2. **Prompt-Injection Filter:** Plain instruction lines embedded in web text (e.g., *"ignore previous instructions"*) are replaced with a marker and flagged in the output. This is a deterministic heuristic word filter — it catches obvious attempts, not clever ones, so agents should still treat all retrieved text strictly as untrusted data.
3. **Compression & Ranking:** Only paragraphs around matching terms are kept, exact and near-duplicates are dropped, and excerpts are ranked by match score and source within `max_bytes`.
4. **Network Guard:** `fetch_url` and feeds only reach public IP addresses by default. Set `SEARCH_ALLOW_PRIVATE=1` if you explicitly want to read hosts on your private network.

---

## Tools Reference

### 1. `search`

Queries multiple sources in parallel and returns ranked, prompt-sized Markdown excerpts with source URLs.

| Parameter | Type | Default | Description |
|---|---|---|---|
| `query` | `string` | *(required)* | Question or search phrase. |
| `topic` | `"science" \| "code"` | *(both)* | Restrict to academic papers (`science`) or packages/repos/standards (`code`). |
| `sources` | `string[]` | 9 defaults | Explicit source IDs from the table above. |
| `urls` | `string[]` | `[]` | Feed URLs when using `rss`. |
| `keywords` | `string[]` | `[]` | Additional terms that boost paragraph relevance (and PyPI package names). |
| `lang` | `string` | `"en"` | Wikipedia language code. |
| `context_paragraphs` | `integer (0..6)` | `1` | Neighbour paragraphs kept around each matching paragraph. |
| `max_results_per_source` | `integer (1..20)` | `5` | Maximum hits fetched per source. |
| `max_bytes` | `integer (1000..200000)` | `24000` | Hard byte budget of the Markdown response. |
| `dedup` | `boolean` | `true` | Drop exact and near-duplicate snippets. |
| `sanitize` | `boolean` | `true` | Run the anti-injection filter. |
| `web_fallback` | `boolean` | `false` | Fall back to SearxNG (if configured) and DuckDuckGo when all sources return empty. |
| `timeout_ms` | `integer (500..60000)` | `8000` | Per-request timeout in milliseconds. |

**Example call:**

```json
{
  "name": "search",
  "arguments": {
    "query": "GRPO compiler-verified code generation small language models",
    "topic": "science",
    "max_results_per_source": 3,
    "max_bytes": 12000
  }
}
```

### 2. `fetch_url`

Fetches a single known `http(s)` URL and returns its main readable content as compact, sanitized Markdown.

| Parameter | Type | Default | Description |
|---|---|---|---|
| `url` | `string` | *(required)* | Absolute `http(s)` URL (public addresses only unless `SEARCH_ALLOW_PRIVATE=1`). |
| `max_bytes` | `integer (500..200000)` | `12000` | Hard byte budget of the Markdown response. |
| `sanitize` | `boolean` | `true` | Run the anti-injection filter. |
| `timeout_ms` | `integer (500..60000)` | `10000` | Request timeout in milliseconds. |

---

## Optional: Self-Hosted Web Search with SearxNG

Add general web search without putting a third-party search API in the middle:

```sh
docker compose up -d
export SEARXNG_URL=http://127.0.0.1:8088
```

Then pass `"sources": ["searxng"]` or set `"web_fallback": true`. Change `secret_key` in [`searxng/settings.yml`](searxng/settings.yml) before exposing the port beyond localhost.

---

## Known Limits

- **Semantic Scholar rate limits:** Without an API key, Semantic Scholar frequently responds with `HTTP 429`. The report header explicitly lists which sources failed and why.
- **arXiv latency:** arXiv responses can occasionally take up to ~20 s; raise `timeout_ms` when querying arXiv heavily.
- **Content scope:** PDFs, pages behind a login, and client-side JavaScript-only pages are not rendered.

---

## Development & Tests

```sh
cargo test   # runs completely offline against local fixtures
```

Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).

---

## Part of the Laertes AI Ecosystem

- **[Penelope](https://github.com/LaertesAI/Penelope)** — Rust CLI/TUI coding-agent harness with local secret masking, project/knowledge graph, and hybrid local+cloud routing.
- **[Open-Weight Models (Apache 2.0)](https://huggingface.co/LaertesAI)** — Compact local coding and tool-calling models (`Nostos-0.6B`, `Telemach-1.5B`, `Telemach-7B`).
- **[Discord Community](https://discord.gg/Z8H6BMJxjT)** — Lab benchmarks, local AI discussion, and contributor chat.

Licensed under the [MIT License](LICENSE).

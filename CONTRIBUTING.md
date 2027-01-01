# Contributing to `laertes-search`

Thanks for your interest in contributing! `laertes-search` is MIT-licensed and aims to stay small, fast, deterministic, and login-free.

## Ways to contribute

- **New login-free source connectors** in `src/sources/` (public APIs or feeds that require no account or API key).
- **HTML extraction & sanitization improvements** in `src/html.rs`, `src/extract.rs`, and `src/sanitize.rs` (backed by fixture tests).
- **Ranking, deduplication, and compression** improvements in `src/dedup.rs` and `src/compress.rs`.
- **Client setup guides & bug reports** for MCP clients (Claude Code, Cursor, OpenCode, Zed, Claude Desktop, etc.).

## Local development

Requirements: Rust `1.82` or newer.

```sh
git clone https://github.com/LaertesAI/laertes-search.git
cd laertes-search
cargo test
```

All tests in `cargo test` run completely offline using local fixtures.

## Pull request guidelines

1. Keep PRs focused on one change (e.g., one connector or one bug fix).
2. Add or update unit/fixture tests so `cargo test` covers your change offline.
3. Never require a mandatory API key, login, or third-party telemetry for default sources.
4. Keep error messages honest and transparent — report per-source failures in the result summary rather than silently swallowing them.

## Community

Have an idea, benchmark, or connector you want to discuss first?
- Open an issue on [GitHub](https://github.com/LaertesAI/laertes-search/issues).
- Join the [Laertes AI Discord](https://discord.gg/Z8H6BMJxjT).

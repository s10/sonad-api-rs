# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.3.0] - 2026-12-25

### Changed

- The first lookup is faster, and the server uses less memory, because it no longer loads the et-en translation lists.

## [0.2.1] - 2026-12-25

### Changed

- The cache file is in `~/.local/share/sonad-api-rs` by default, no longer in the folder where the server starts. To keep the old cache, stop the server and run this in the old folder before you start the new version for the first time: `mkdir -p ~/.local/share/sonad-api-rs && mv cache.sqlite* ~/.local/share/sonad-api-rs/`. Or set `CACHE_FILE=cache.sqlite`.
- `CACHE_FILE` is required if `HOME` is not set.

## [0.2.0] - 2026-12-25

### Added

- `/metrics` for Prometheus on the internal server

## [0.1.0] - 2026-12-25

### Added

- `/v2/{word}` with word forms, meanings, translations of meanings and links to recordings
- English words with `/v2/{word}?lg=en`, and translations in both directions
- Text tables with `/v2/ascii/{word}` and word origins with `/v2/etymology/{word}`
- MCP server at `/mcp` with tools, prompts and resources for language models
- Permanent cache of Ekilex responses in a SQLite file
- Limit of 60 requests per minute and IP address
- Internal server with `/healthz`
- Binary for macOS on Apple silicon and container image for Linux on x86-64

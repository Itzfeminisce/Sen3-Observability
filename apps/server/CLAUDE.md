# Rustrak Server (index)

Full text: `archive/CLAUDE-full.md` (next to this file). Never read it whole: run the Read line under a section and read only those lines.

The Rust API server. Actix-web 4, SQLx against SQLite (default) or PostgreSQL (feature `postgres`), Tokio for background work. Root context: `/CLAUDE.md`.

## Layout
Directory map of `src/` and what each module owns.
Read: `sed -n 6,27p archive/CLAUDE-full.md` (lines 6-27)

## Ingestion is two-phase
Synchronous ingest under 50ms (parse, validate, store), then background processing.
Read: `sed -n 28,39p archive/CLAUDE-full.md` (lines 28-39)

## Three ways to authenticate
Session cookie, API token and DSN key: who uses which and how.
Read: `sed -n 40,53p archive/CLAUDE-full.md` (lines 40-53)

## Permissions (`src/models/rbac.rs`)
Roles, scopes and how access is checked.
Read: `sed -n 54,95p archive/CLAUDE-full.md` (lines 54-95)

## The MCP server at `/mcp`
`routes/mcp.rs` endpoint and `src/mcp/` tools; how tools are added.
Read: `sed -n 96,145p archive/CLAUDE-full.md` (lines 96-145)

## It also serves the dashboard
`routes/dashboard.rs` mounts the compiled dashboard at `/`; API prefixes kept.
Read: `sed -n 146,166p archive/CLAUDE-full.md` (lines 146-166)

## `openapi.json` is a contract
`@rustrak/client` is generated from it; drift check in CI.
Read: `sed -n 167,189p archive/CLAUDE-full.md` (lines 167-189)

## Tests
Commands and suites (unit, integration, e2e, Postgres).
Read: `sed -n 190,210p archive/CLAUDE-full.md` (lines 190-210)

## Conventions
`rustfmt` and `clippy` clean before a commit; further server rules.
Read: `sed -n 211,219p archive/CLAUDE-full.md` (lines 211-219)

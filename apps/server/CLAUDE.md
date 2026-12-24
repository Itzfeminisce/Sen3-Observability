# Sen3 Server (index)

Full text: `archive/CLAUDE-full.md` (next to this file). Never read it whole: run the Read line under a section and read only those lines.

The Rust API server. Actix-web 4, SQLx against SQLite (default) or PostgreSQL (feature `postgres`), Tokio for background work. Root context: `/CLAUDE.md`.

## Ingestion is two-phase
Synchronous ingest under 50ms (parse, validate, store), then background processing.
Read: `sed -n 13,29p archive/CLAUDE-full.md` (lines 13-29)

## Four ways to authenticate
| Method | Who | How | |---|---|---|
Read: `sed -n 30,55p archive/CLAUDE-full.md` (lines 30-55)

## Permissions (`src/models/rbac.rs`)
Roles, scopes and how access is checked.
Read: `sed -n 56,99p archive/CLAUDE-full.md` (lines 56-99)

## The MCP server at `/mcp`
`routes/mcp.rs` endpoint and `src/mcp/` tools; how tools are added.
Read: `sed -n 100,149p archive/CLAUDE-full.md` (lines 100-149)

## It also serves the dashboard
`routes/dashboard.rs` mounts the compiled dashboard at `/`; API prefixes kept.
Read: `sed -n 150,170p archive/CLAUDE-full.md` (lines 150-170)

## `openapi.json` is a contract
`@rustrak/client` is generated from it; drift check in CI.
Read: `sed -n 171,193p archive/CLAUDE-full.md` (lines 171-193)

## Tests
Commands and suites (unit, integration, e2e, Postgres).
Read: `sed -n 194,214p archive/CLAUDE-full.md` (lines 194-214)

## Conventions
`rustfmt` and `clippy` clean before a commit; further server rules.
Read: `sed -n 215,222p archive/CLAUDE-full.md` (lines 215-222)

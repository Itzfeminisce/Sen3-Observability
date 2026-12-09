<div align="center">

[![CI](https://github.com/Itzfeminisce/sen3-observability/actions/workflows/ci.yml/badge.svg)](https://github.com/Itzfeminisce/sen3-observability/actions/workflows/ci.yml)
[![Dashboard E2E](https://github.com/Itzfeminisce/sen3-observability/actions/workflows/e2e.yml/badge.svg)](https://github.com/Itzfeminisce/sen3-observability/actions/workflows/e2e.yml)
[![License](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)](LICENSE)

**[Documentation](https://github.com/Itzfeminisce/sen3-observability#readme)** ·
[Quickstart](#quickstart) ·
[Roadmap](https://github.com/Itzfeminisce/sen3-observability#readme) ·
[Changelog](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/server/CHANGELOG.md) ·
[Report a bug](https://github.com/Itzfeminisce/sen3-observability/issues)

</div>

Sen3 is a self-hosted error tracker that also takes logs, transactions,
release health and AI-agent traces.

Sen3 is a fork of [Rustrak](https://github.com/rustrak/rustrak), licensed
under AGPL-3.0 like the original.

It speaks the Sentry protocol rather than a lookalike of it, so the SDK you
already have points at Sen3 by changing one string. No new agent to install,
no vendor library to swap, no code to rewrite. It runs as a single process
with SQLite by default, which means the whole install is one compose file and
nothing to provision.

<img width="2000" height="1000" alt="Sen3 project overview: error trend, new issues and crash-free sessions" src="https://github.com/user-attachments/assets/8d2d4474-a568-4e81-aa9f-9fc2d24401d9" />

## Why Sen3

Error tracking usually comes two ways: a SaaS bill that scales with your worst
day, or a self-hosted stack that wants its own machine. Sen3 is the third
option: the same protocol, on hardware you already have.

Two design decisions do most of that work. **The dashboard is static files the
server hands out**, so one small process answers both the API and the UI, and
an image built without the dashboard is a complete product on its own. And
**ingestion is two-phase**. The endpoint parses the envelope, writes
it to disk and returns `200`; a spawned task then does the database work.
Accepting an event never waits on the database, which is what stops a traffic
spike from becoming a timeout inside your app. On a 4-core box with SQLite, a
burst of 20,000 events is accepted at about 5k events per second with the
server peaking under 60 MB of memory.

<img width="2000" height="760" alt="Sen3 resource numbers: memory and throughput" src="https://github.com/user-attachments/assets/25985660-7e37-40a3-a113-f89d88093310" />

No per-event pricing, no sampling you did not ask for, and no seat you have to
justify to anyone.

## Quickstart

SQLite is the default, so this is the whole install. There is no database to
provision and no broker to run.

This is the repository's `docker-compose.yml`:

```yaml
services:
  server:
    image: rustrak/rustrak-server:latest
    ports: ["8080:8080"]
    volumes: [rustrak_data:/data]
    environment:
      - SESSION_SECRET_KEY=${SESSION_SECRET_KEY}
      - CREATE_SUPERUSER=${CREATE_SUPERUSER}
    restart: unless-stopped

volumes:
  rustrak_data:
```

```bash
export SESSION_SECRET_KEY=$(openssl rand -hex 32)
export CREATE_SUPERUSER=admin@example.com:changeme123
docker compose up -d
```

Open <http://localhost:8080> and sign in with those credentials. One container
answers both the dashboard and the API, so there is no second port and no
address to tell one half about the other. Want the dashboard on a different
host from your data? `rustrak/rustrak-ui` is the same dashboard behind nginx;
see the [production guide](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/configuration/production.mdx#dashboard-on-its-own-host).

Running at scale? `docker-compose.postgres.yml` runs the `:postgres` image next
to a PostgreSQL service. The
[installation guide](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/getting-started/installation.mdx)
has both setups and the production notes.

## Point your SDK at it

Sen3 accepts the standard Sentry envelope, so migrating is a configuration
change rather than a project. Create a project, copy its DSN, and change one
line. Your SDK never learns it is talking to something else.

<img width="2000" height="700" alt="Sending events to Sen3 with a Sentry SDK DSN" src="https://github.com/user-attachments/assets/24ecaf98-444b-43e5-a159-493bec082788" />

```python
# Python
import sentry_sdk
sentry_sdk.init(dsn="http://<key>@localhost:8080/<project_id>")
```

```javascript
// JavaScript
import * as Sentry from "@sentry/browser";
Sentry.init({ dsn: "http://<key>@localhost:8080/<project_id>" });
```

```go
// Go
sentry.Init(sentry.ClientOptions{Dsn: "http://<key>@localhost:8080/<project_id>"})
```

Any Sentry SDK works, in any language. If you are already sending to Sentry, you
can point a second DSN at Sen3 and compare the two before committing.

## What's inside

### Errors

Events are grouped into issues by a deterministic fingerprint: the one your SDK
sent if it sent one, otherwise exception type plus the first line of the message
plus the transaction. Same input, same group, every time, so an issue does not
split in two after a deploy.

From the list you can triage in bulk, filter by status, and read each issue's
24-hour trend without opening anything. Upload source maps and a minified frame
resolves back to the line you actually wrote.

<img width="2000" height="880" alt="Sen3 issues list" src="https://github.com/user-attachments/assets/b25d7022-e9e9-4e92-bfea-e271c3044f53" />

### AI agent traces

Turn on your SDK's AI integration and agent runs appear on their own page: runs
over time, duration percentiles, top models by calls and by tokens, top tools,
and a per-trace waterfall of every LLM call, tool call and handoff in order.

Sen3 reads Sentry's Spans Protocol v2, the batched format the real SDKs use
for AI spans, verified against `@sentry/node` with the Vercel AI SDK. It also
takes standalone OTel-style spans that have no parent transaction. When one agent
hands off to another mid-run, the trace lists every agent involved, not just the
first.

<img width="2000" height="960" alt="Sen3 AI agent monitoring" src="https://github.com/user-attachments/assets/7f5a21d1-2e0f-4f9e-8960-28f11687205f" />

There is no server-side setup. One integration in `Sentry.init` is the whole
change:

```javascript
import * as Sentry from '@sentry/node';

Sentry.init({
  dsn: 'http://<key>@localhost:8080/<project_id>',
  integrations: [Sentry.vercelAIIntegration()],
});
```

And there is deliberately **no spend widget**. Per-model pricing goes stale
faster than we could ship it, so Sen3 reports exact token counts and leaves
the multiplication to you.

### Performance

Transactions and spans flow through a processor pipeline onto a performance
dashboard, ranked by p95. Latency is coloured against thresholds rather than left
as raw numbers: green under a second, amber under three, red beyond. The row that
needs attention is the one that looks wrong.

Open a transaction for its span waterfall and its measurements.

**OpenTelemetry (OTLP/HTTP JSON).** An OTel exporter can send traces straight to
`POST /api/<project_id>/otlp/v1/traces` (base URL `https://<host>/api/<project_id>/otlp`)
with `Content-Type: application/json` and `X-Sentry-Auth: Sentry sentry_key=<key>`.
Root spans become transactions, and `gen_ai.*` spans show on the AI agents page.
Protobuf is not accepted.

<img width="2000" height="800" alt="Sen3 performance view" src="https://github.com/user-attachments/assets/6aa077b2-c7dd-490d-a864-78703da8b96a" />

### Logs

Errors tell you what broke. Logs tell you what your app was doing when it did
not. Sen3 stores structured logs as a first-class event type on the same
envelope endpoint, with six severities from `trace` to `fatal`, their own filter,
and per-row attributes that keep their types.

A log emitted inside an active span carries the `trace_id`, so it links back to
the request it came from.

<img width="2000" height="840" alt="Sen3 structured logs view" src="https://github.com/user-attachments/assets/c947ccd2-18c5-4588-b737-d2f3620dfa70" />

Logging is off by default in Sentry SDKs. Opt in once, then use the logger:

```javascript
Sentry.init({
  dsn: 'http://<key>@localhost:8080/<project_id>',
  enableLogs: true,
});

Sentry.logger.info('User signed up', { userId: 4172, plan: 'pro' });
```

### Release health

Sessions are tracked with full Sentry SDK compatibility and aggregated per
release, which turns "is this deploy worse than the last one" into two numbers:
**crash-free sessions** and **crash-free users**.

Both are tiered rather than printed flat: green at 99% or above, amber at 95%,
red below. A release at 96% is not fine and should not read as if it were.

<img width="2000" height="760" alt="Sen3 releases view" src="https://github.com/user-attachments/assets/f5edde0b-a4c2-4b99-a1e0-6f95d7776c39" />

### Alerts

Alert rules fire on three events, and each rule chooses its own destination:

| Trigger | When it fires |
|---|---|
| `new_issue` | A new issue is detected for the first time |
| `regression` | A resolved issue reappears |
| `unmute` | A muted issue is unmuted |

Destinations are Slack (incoming webhook or bot token), SMTP email, or a plain
JSON webhook. Credentials belong to the instance and are configured once;
routing belongs to the rule.

<img width="2000" height="720" alt="Sen3 alerts view" src="https://github.com/user-attachments/assets/7460d258-c413-4bcc-b0f5-60e7e8ee6c63" />

### Teams, storage and retention

Projects carry three roles, **Admin**, **Member** and **Viewer**, with
invitations, so a contractor can be given one project and nothing else.

The server also reports its own storage usage and enforces configurable
retention, with manual cleanup and source-map garbage collection on demand. That
matters more on a self-hosted instance than on a hosted one: nobody else is going
to notice the disk filling up.

### Getting around

`⌘K` opens a command bar over any screen. Projects and settings are two fixed
sections, with the highlighted project's pages in a preview column, so Enter on
a project goes to the project and its pages stay one keystroke away. Typing
flattens everything into one relevance-ordered list.

### On your phone

The dashboard is a Progressive Web App. Open your Sen3 instance in Safari or
Chrome, add it to your home screen, and it launches full screen like a native
app, with a bottom tab bar and screens built for touch instead of a shrunken
desktop page. There is no app store build and nothing extra to deploy: the
phone talks to the same server.

<img width="2000" height="1100" alt="wp-mobile" src="https://github.com/user-attachments/assets/002b6433-4167-4b04-8c5a-4e7d8c483e30" />

## Plugins (beta)

Sen3 stays small on purpose, and its core follows Sentry. Features Sentry
does not have, or that only some teams use, would make everyone pay for them
in memory and complexity. Plugins let Sen3 grow without that: whoever needs
something installs it from **Settings → Plugins** in one click, and whoever
does not never notices.

<img width="2000" height="900" alt="The Web Traffic plugin's overview inside Sen3, with its pages under its own name in the project sidebar" src="https://github.com/user-attachments/assets/a40d7dff-0039-470e-b6f8-b2214c41665e" />

The first one is **Web Traffic**: who visits your site and where they come
from, without cookies. Missing something? Build it as a plugin instead of
another app. See the [plugins documentation](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/plugins/overview.mdx).

## From code, and from your editor

The REST API has a typed client, and the server has an MCP endpoint built in,
so an assistant can triage your instance in the same session it is writing the
fix. Turn it on in **Settings → AI assistants (MCP)** and point Claude, Cursor
or any MCP client at `https://<your-rustrak>/mcp` with an API token: there is
nothing to install. See the [MCP guide](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/sdks/mcp.mdx).

```bash
npm install @rustrak/client   # the REST API, typed
```

| Package | Version | What it is |
|---|---|---|
| [`@rustrak/client`](https://www.npmjs.com/package/@rustrak/client) | [![npm](https://img.shields.io/npm/v/@rustrak/client?style=flat-square)](https://www.npmjs.com/package/@rustrak/client) | TypeScript client. Every method returns `Result<T, RustrakError>` and never throws, so a call that can fail says so in its type |

The OpenAPI spec is browsable in the [API reference](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/server/openapi.json).

## Telemetry

In Sen3 this is **off by default** and a build without `SEN3_TELEMETRY_KEY`
can never send it. Set `SEN3_TELEMETRY=on` to opt in. When on, the server
sends one anonymous report every six hours: version, platform,
memory, and counters such as "how many ingests were rejected" or "which
routes returned 500". Never IPs, names, URLs, events or messages. It is what
lets a memory regression or a new panic show up across installations after
a release, and it costs one atomic increment per request.

```bash
SEN3_TELEMETRY=on    # opt in; DO_NOT_TRACK=1 still wins
```

Every field is listed in the
[telemetry page](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/configuration/telemetry.mdx),
and `GET /api/telemetry/preview` shows the exact document before it leaves.

Self-reporting is separate and off unless you set `SEN3_SELF_DSN`. It sends this
server's own panics and 5xx errors (no request data, headers or IPs) to that DSN
only, never to a third party.

## Documentation

| | |
|---|---|
| [Getting started](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/getting-started/overview.mdx) | What Sen3 is and how it fits together |
| [Installation](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/getting-started/installation.mdx) | Self-hosting, PostgreSQL, production notes |
| [Configuration](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/configuration/environment.mdx) | Every environment variable |
| [API reference](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/reference/api.mdx) | Endpoints and schemas |
| [Architecture](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/reference/architecture.mdx) | Two-phase ingestion, grouping, storage |

Questions, ideas or something to show? Join [GitHub Discussions](https://github.com/Itzfeminisce/sen3-observability/discussions). Bugs go to [Issues](https://github.com/Itzfeminisce/sen3-observability/issues).

## Contributors

People who have contributed code, translations or documentation to Sen3.

<div align="center">

<a href="https://github.com/Itzfeminisce/sen3-observability/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=Itzfeminisce/sen3-observability" alt="Sen3 contributors" />
</a>

</div>

[CONTRIBUTING.md](CONTRIBUTING.md) covers the local setup, the test suite and
the quality gate. Issues tagged
[good first issue](https://github.com/Itzfeminisce/sen3-observability/labels/good%20first%20issue)
are a reasonable place to start.

## Sponsors

Sen3 has no paid tier and no hosted plan. Development is funded through
GitHub Sponsors and [Open Collective](https://opencollective.com/rustrak).

<table align="center">
<tr>
<td align="center" width="180">
  <a href="https://github.com/scorewarrior">
    <img src="https://avatars.githubusercontent.com/u/135209230?s=180&v=4" width="90" height="90" alt="Scorewarrior" />
    <br />
    <sub><b>Scorewarrior</b></sub>
  </a>
</td>
<td align="center" width="180">
  <a href="https://tableplus.com">
    <img src="https://avatars.githubusercontent.com/u/29408238?s=180&v=4" width="90" height="90" alt="TablePlus" />
    <br />
    <sub><b>TablePlus</b></sub>
  </a>
</td>
<td align="center" width="180">
  <a href="https://github.com/ZerGo0">
    <img src="https://avatars.githubusercontent.com/u/18653821?s=180&v=4" width="90" height="90" alt="ZerGo0" />
    <br />
    <sub><b>ZerGo0</b></sub>
  </a>
</td>
<td align="center" width="180">
  <a href="https://wdes.fr/">
    <img src="https://images.opencollective.com/wdes/7cbd299/logo.png?height=180" width="90" height="90" alt="Wdes" />
    <br />
    <sub><b>Wdes</b></sub>
  </a>
</td>
</tr>
</table>

<div align="center">

  <img src="https://img.shields.io/badge/Sponsor%20Rustrak-EA4AAA?style=for-the-badge&logo=githubsponsors&logoColor=white" alt="Sponsor Sen3 on GitHub" />
</a>
<a href="https://opencollective.com/rustrak">
  <img src="https://img.shields.io/badge/Open%20Collective-7FADF2?style=for-the-badge&logo=opencollective&logoColor=white" alt="Support Sen3 on Open Collective" />
</a>

</div>

## License

AGPL-3.0, except `@rustrak/client`, which is MIT. See [LICENSING.md](LICENSING.md). Copyright © 2026 Abian Suarez.

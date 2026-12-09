# Sen3 UI

The [Sen3](https://github.com/Itzfeminisce/sen3-observability#readme) dashboard on its own host: nginx serving the dashboard and proxying the API to a Sen3 server.

**Most installations do not need this image.** `rustrak/rustrak-server` already serves the dashboard from `/`. Use this one only to keep the dashboard on a different host from the server.

Sen3 is an open-source, self-hosted error tracker written in Rust and compatible with the official Sentry SDKs. Source (AGPL-3.0): https://github.com/Itzfeminisce/sen3-observability

## Usage

Run the server with `SEN3_DASHBOARD=off`, then:

```bash
docker run -d \
  --name rustrak-ui \
  -p 3000:3000 \
  -e SEN3_API_URL=https://sen3.example.com \
  rustrak/rustrak-ui:latest
```

Session cookies travel on this connection, so a server on another host is reached over `https://`; nginx verifies its certificate. Plain `http://` is for a server on the same Docker network, as in the default.

| Variable | Default | Description |
|---|---|---|
| `SEN3_API_URL` | `http://server:8080` | Sen3 server the API is proxied to. No path, no trailing slash. |
| `PORT` | `3000` | Port nginx listens on |

See [Dashboard on its own host](https://github.com/Itzfeminisce/sen3-observability/blob/main/apps/docs/content/configuration/production.mdx#dashboard-on-its-own-host).
